//! The conscience's live learning loop.
//!
//! **Capture** (hooks, deterministic, 0 tokens): an engineer correction is a prompt that pushes
//! back on what the drone just proposed ("no…", "double check…", "why do you…"), or a rejected
//! tool call / plan whose rejection carries the engineer's words. Each becomes a raw *episode*:
//! the task, the drone's proposal, the correction.
//!
//! **Generalise** (`borg learn`, at session end, one model call per episode): the episode becomes a
//! lesson (question + situations → consequence) or is merged into an existing lesson that
//! expresses the same concern — the old wording is kept in `history` and `support` grows, so the
//! library consolidates instead of piling up near-duplicates. Each lesson lists the engineers
//! (git user.email) whose corrections it was learned from, its area (the kind of concern, for trust per
//! engineer × area, trust.rs) and, when the correction contradicts a lesson it was shown, which
//! lessons it `supersedes`; all from the same model call.
//!
//! **Outcomes** (`borg learn`, 0 tokens): a merge into a lesson the conscience asked earlier in the
//! same session, or a new lesson superseding one it asked, means asking did not prevent the
//! correction; a correction siding with one side of a rendered disagreement corrects the other
//! sides instead; see outcome.rs.
//!
//! **Vetoes** (`borg no`, veto.rs): an engineer's "no" is an episode of kind `veto`, asked with its own
//! prompt (`veto::OPENING`), whose answer may also name an invariant. It is learned at the end of any
//! session, not only its own (a terminal veto may name an ended session). A veto merged into a lesson
//! an earlier veto made counts as `veto_repeat`; an invariant of a lesson placed in this store becomes
//! a proposed constraint in the queen's queue (`veto::propose`), never a constraint.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::conscience::{self, Challenge};
use crate::jsonl::{Each, Entries, Str, Valid};
use crate::outcome;
// After `MAX_FAILURES` failed model calls in a row `borg learn` stops (runner.rs: the model is
// unavailable, and asking about every remaining episode would only burn time and quota).
use crate::runner::MAX_FAILURES;
use crate::trust;

pub mod candidates;
pub mod regret;

// Detectors: a literal that failed to build would match nothing (no correction, no rejection, no
// denial seen), never more; `literals_build` proves they build.
static CORRECTION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(no\b|nope|don'?t|do not|stop|wrong|that'?s not|not what|why did you|why do you|i said|instead|you should|never\b|always\b|please don'?t|double check|carefully check|check against|are you sure|hmm|but\b|just a second|still\b|can'?t we|don'?t we|isn'?t)").ok()
});
static REJECTION: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?is)want to proceed with this tool use.*?the user said:\s*(.*)").ok());
/// A tool call the engineer refused without saying why: omp's approval prompt ("Tool call denied by
/// user: bash"), omp over ACP ("Tool call rejected by user (bash)"), Claude's plain rejection.
static DENIAL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(tool call denied by user: |tool call rejected by user \(|the user doesn'?t want to proceed with this tool use)").ok()
});

/// The longest excerpt an episode keeps of a correction, a rejected tool call, and the task as the
/// learn prompt shows it. Guard: bounds what one episode adds to the store and to its prompt (a pasted
/// log would otherwise go in whole); a regret's excerpts share it (regret.rs `CAP`).
pub const EXCERPT_CHARS: usize = 1500;
/// The session's task an episode keeps (hook.rs `capture_prompt`): the prompt it started from. Guard:
/// bounds the `.task` state file and each episode's `task` (a pasted spec would otherwise go in whole);
/// the learn prompt shows its first `EXCERPT_CHARS`.
pub const TASK_CHARS: usize = 3000;
/// The end of the drone's last proposal an episode keeps (hook.rs `proposal`). Guard: bounds one
/// episode's `agent` text.
pub const PROPOSAL_CHARS: usize = 2000;

/// A prompt that pushes back on the drone's last proposal (same heuristic as the offline miner).
pub fn is_correction(prompt: &str) -> bool {
    let t = prompt.trim();
    t.len() > 3 && !t.starts_with('<') && CORRECTION.as_ref().is_some_and(|r| r.is_match(t))
}

/// How a prompt becomes a correction episode (`BORG_CORRECTION_GATE`): `model` (default), every prompt
/// after a proposal is a candidate a model judges (candidates.rs), or `regex`, the English openers of
/// `is_correction` (reports/correction-gate.md: the model gate passed its pre-registered check).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gate {
    Regex,
    #[default]
    Model,
}

/// The gate `BORG_CORRECTION_GATE` names: `regex`, else `model`.
pub fn gate() -> Gate {
    match std::env::var("BORG_CORRECTION_GATE").as_deref() {
        Ok("regex") => Gate::Regex,
        _ => Gate::Model,
    }
}

/// The prefix of `s` of at most `n` chars, borrowed.
pub(crate) fn head_chars(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// The suffix of `s` of at most `n` chars, borrowed.
pub(crate) fn tail_chars(s: &str, n: usize) -> &str {
    if n == 0 {
        return "";
    }
    s.char_indices().rev().nth(n - 1).map_or(s, |(i, _)| &s[i..])
}

/// The engineer's words from a rejected tool call or plan, if any.
pub fn rejection(error: &str) -> Option<String> {
    let said = REJECTION.as_ref()?.captures(error)?.get(1)?.as_str();
    let said = said.split("Note: The user").next().unwrap_or(said).trim();
    (said.len() > 3).then(|| said.chars().take(EXCERPT_CHARS).collect())
}

/// A refusal that carries no words (see `DENIAL`): the engineer's reason is their next prompt.
pub fn denied(error: &str) -> bool {
    rejection(error).is_none() && DENIAL.as_ref().is_some_and(|r| r.is_match(error))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Episode {
    pub id: String,
    pub ms: i64,
    pub repo: String,
    pub session: String,
    pub task: String,
    pub agent: String,
    pub rejected_tool: Option<String>,
    pub correction: String,
    /// Who corrected: `git config user.email` in the episode's cwd, empty if unknown.
    #[serde(default)]
    pub engineer: String,
    /// Empty for a correction; `regret::KIND` for a decision a later session fixed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regret: Option<regret::Regret>,
    /// How the engineer said it, where that is not a prompt or a rejected tool call: [`ANSWER`] for an
    /// answer to the agent's own question (the questions and their options are the `agent` text).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
    /// The harness whose transcript the episode was read from (`Harness::name`); empty for one the hook
    /// captured live.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub harness: String,
    /// That harness's version as its transcript names it (Claude Code's `version`, omp's
    /// `runtime.version`, opencode 1.x's session `version`, Codex's `cli_version`); empty where it names none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub harness_version: String,
}

/// `Episode::via` of an answer to the agent's own question, and its `why` in the usage statistics.
pub const ANSWER: &str = "answer";
/// `Episode::via` of a correction the engineer recorded in a collective by name (`borg correct
/// --collective`): placed there explicitly, so `borg learn` never holds it for its repo's route
/// ([`held`]).
pub const CORRECT: &str = "correct";

/// Two prompt episodes of one session this close together are the same correction. Method: a dedupe
/// window; the live hook's capture time and the transcript's message time of one prompt differ by a
/// second or two, two corrections of a session by far more. Episodes of a tool call are matched by
/// their id and words instead ([`Known::holds`]).
pub const SAME_MS: i64 = 5_000;

/// The id of an episode read from a transcript: `<session8>-T<call>` for one about a tool call (the
/// harness's own id for it: Claude's `tool_use_id`, omp's `toolCallId`, opencode's part id, Codex's
/// `call_id`), else `<session8>-<ms>` as the hook names a prompt's. Content, never a position: a
/// transcript still being written cannot shift it.
pub fn transcript_id(session: &str, call: &str, ms: i64) -> String {
    let s8: String = session.chars().take(8).collect();
    if call.is_empty() { format!("{s8}-{ms}") } else { format!("{s8}-T{call}") }
}

/// A 64-bit key of a correction's words with its whitespace collapsed (the hook and a transcript may wrap
/// or pad the same words differently): blake3 of the words joined by one space, streamed through a stack
/// buffer ([`Batched`]), no allocation.
pub(crate) fn words_key(t: &str) -> u64 {
    let mut h = blake3::Hasher::new();
    let mut b = Batched { buf: [0; 4096], len: 0 };
    for (i, w) in t.split_whitespace().enumerate() {
        if i > 0 {
            b.push(&mut h, b" ");
        }
        b.push(&mut h, w.as_bytes());
    }
    h.update(&b.buf[..b.len]);
    let mut first = [0u8; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    u64::from_le_bytes(first)
}

/// Bytes on their way into a blake3 hasher, gathered so it sees few large updates: per word, its
/// per-update cost would dominate. The digest is the same however the stream is cut.
struct Batched {
    buf: [u8; 4096],
    len: usize,
}

impl Batched {
    /// Appends `bytes`, first flushing into `h` what no longer fits; bytes longer than the buffer go to
    /// `h` directly.
    fn push(&mut self, h: &mut blake3::Hasher, bytes: &[u8]) {
        if self.len + bytes.len() > self.buf.len() {
            h.update(&self.buf[..self.len]);
            self.len = 0;
        }
        if bytes.len() > self.buf.len() {
            h.update(bytes);
            return;
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
    }
}

/// What a store already holds, so an episode read again (the transcript sweep, session end,
/// `borg assimilate`) is never appended twice. Read once, then grown with what is appended. It holds the
/// store's erased episodes too (forget.rs `Erased`): one `borg memory forget` removed never comes back.
#[derive(Debug, Default)]
pub struct Known {
    ids: HashSet<String>,
    /// Per session: each episode's time, whether it was a prompt's, whether a transcript named it by its
    /// tool call ([`from_call`]), and its words' key ([`words_key`]).
    sessions: HashMap<String, Vec<Held>>,
    erased: crate::forget::Erased,
}

impl Known {
    /// The episodes of `store`'s `episodes.jsonl`, and its erased ones.
    pub fn read(store: &Path) -> Self {
        let mut k = Known { erased: crate::forget::Erased::read(store), ..Known::default() };
        for e in read_jsonl::<Episode>(&store.join("episodes.jsonl")) {
            k.add(&e);
        }
        k
    }

    /// Whether `e` is already held: an episode with its id; one of its session with the same words that no
    /// transcript named by its call (the hook stamps capture time, a transcript message time, so their ids
    /// differ; two calls the transcript named are two events, whatever their words); or, for a prompt's
    /// episode, a prompt's of its session within [`SAME_MS`] (the hook and the transcript cut a prompt
    /// alike, but an older store's wording may differ). An answer is matched by its id alone: only a
    /// transcript records answers, and the same pick to two questions is two answers.
    pub fn holds(&self, e: &Episode) -> bool {
        if self.ids.contains(&e.id) {
            return true;
        }
        let said = words_key(&e.correction);
        let (prompt, answer) = (prompt_episode(e), e.via == ANSWER);
        let key = crate::forget::Said { session: &e.session, ms: e.ms, words: said, prompt };
        if self.erased.holds_key(&e.id, &key, answer) {
            return true;
        }
        self.sessions.get(&e.session).is_some_and(|seen| {
            seen.iter().any(|h| (!answer && !h.from_call && h.key == said) || (prompt && h.prompt && h.ms.abs_diff(e.ms) < SAME_MS.unsigned_abs()))
        })
    }

    /// Remember `e` as held.
    pub fn add(&mut self, e: &Episode) {
        self.add_key(&e.id, &e.session, e.ms, prompt_episode(e), from_call(e), words_key(&e.correction));
    }

    /// Remember as held the episode `id` of `session` at `ms`, whether it was a prompt's, whether a
    /// transcript named it by its call, and its words' `key` ([`words_key`]): `add` without an `Episode`.
    pub(crate) fn add_key(&mut self, id: &str, session: &str, ms: i64, prompt: bool, from_call: bool, key: u64) {
        if !self.ids.contains(id) {
            self.ids.insert(id.to_owned());
        }
        let held = Held { ms, prompt, from_call, key };
        match self.sessions.get_mut(session) {
            Some(seen) => seen.push(held),
            None => {
                self.sessions.insert(session.to_owned(), vec![held]);
            }
        }
    }
}

/// One held episode, as [`Known::holds`] compares it.
#[derive(Debug)]
struct Held {
    ms: i64,
    prompt: bool,
    from_call: bool,
    key: u64,
}

/// Whether a transcript named `e` by its tool call ([`transcript_id`]'s `<session8>-T<call>`); the hook
/// names its episodes `<session8>-<ms>`.
fn from_call(e: &Episode) -> bool {
    from_call_id(&e.id, &e.session)
}

/// [`from_call`] of the episode `id` of `session`.
pub(crate) fn from_call_id(id: &str, session: &str) -> bool {
    id.strip_prefix(head_chars(session, 8)).is_some_and(|rest| rest.starts_with("-T"))
}

/// An episode said in a prompt: a pushback or a veto, not a rejected tool call or an answer.
pub(crate) fn prompt_episode(e: &Episode) -> bool {
    e.rejected_tool.is_none() && e.via.is_empty() && e.kind != regret::KIND
}

impl AsMut<Episode> for Episode {
    fn as_mut(&mut self) -> &mut Episode {
        self
    }
}

/// Appends to `store` each of `eps` it does not hold yet ([`Known`]), each counted as
/// `record_episode_in` counts it, and returns those appended, in order. `ready` completes an episode
/// (its repo, its engineer) just before it is appended, so one already held costs nothing. The one
/// entry for transcript capture (the transcript sweep, `borg assimilate --apply`).
///
/// What the store holds is read under the lock of its `episodes.jsonl`, which every caller of this
/// takes: a writer that read the store earlier (an assimilate that learned another collective
/// meanwhile, a turn-end sweep of the same session) never appends an episode another one appended
/// since.
///
/// # Errors
/// When an episode cannot be appended; none after it is.
pub fn record_new_in<T: AsMut<Episode>>(store: &Path, eps: Vec<T>, ready: impl FnMut(&mut T)) -> std::io::Result<Vec<T>> {
    append_new_in(store, "episodes.jsonl", Known::read, eps, ready, true)
}

/// Under the lock of `store`'s `file` and the store's write fence (live.rs `fenced`: no erase between
/// the read of `known`, erased episodes included, and the appends): appends to it each of `eps` the
/// `known` set read then does not hold, each counted as a correction when `count`, and returns those
/// appended. `record_new_in` and `candidates::record_new_in`.
fn append_new_in<T: AsMut<Episode>>(
    store: &Path,
    file: &str,
    known: impl FnOnce(&Path) -> Known,
    eps: Vec<T>,
    mut ready: impl FnMut(&mut T),
    count: bool,
) -> std::io::Result<Vec<T>> {
    if eps.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(store)?;
    let path = store.join(file);
    crate::live::fenced(&path, || {
        let mut known = known(store);
        let mut appended = Vec::with_capacity(eps.len());
        for mut x in eps {
            if known.holds(x.as_mut()) {
                continue;
            }
            ready(&mut x);
            append_jsonl(&path, x.as_mut())?;
            if count {
                count_correction(store, x.as_mut());
            }
            known.add(x.as_mut());
            appended.push(x);
        }
        Ok(appended)
    })
}

/// A lesson as stored: the conscience's `Challenge` plus provenance and consolidation state.
/// Append-only: a merge writes a new version with the same id; readers keep the latest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lesson {
    pub id: String,
    pub origin_ms: i64,
    pub repo: String,
    pub question: String,
    pub situations: Vec<String>,
    pub consequence: String,
    pub support: u32,
    pub episodes: Vec<String>,
    pub history: Vec<Value>,
    pub version: u32,
    /// Engineers whose corrections this lesson was learned from, first contributor first.
    #[serde(default)]
    pub engineers: Vec<String>,
    /// When each later engineer joined (ms of their first episode merged in): trust.rs counts a
    /// lesson's outcomes for an engineer only from then on. The first contributor is absent.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joined: std::collections::BTreeMap<String, i64>,
    /// Kind of concern (trust.rs `AREAS`), set by the generalising model call; "other" if absent.
    #[serde(default = "other_area")]
    pub area: String,
    /// Existing lessons this one replaces or contradicts; the conscience asks this one instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<String>,
    /// "queen" for a queen answer (queen.rs), "import" for team knowledge read from a directory
    /// (assimilate_dir.rs), kept across merges; empty for learned lessons.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Where the lesson applies, as names (systems, repos, services: "Orion", "harbor_orion"). Empty:
    /// wherever it matches. A scoped lesson is asked only when the drone's context names one of them
    /// (conscience.rs `in_scope`), so a team rule for one system never reaches another.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scope: Vec<String>,
    /// The outside rule or idiom this lesson replaces, and why ("upstream petri-net-design seeds a budget
    /// with a reset arc; Orion drains instead because ..."). Lessons replace lessons via `supersedes`;
    /// this names what is not a lesson (a vendored skill, upstream docs). Rendered with the question:
    /// an override that does not name what it replaces loses to it (seen in an earlier eval).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub overrides: String,
    /// Source location of an imported lesson (`path:line` in the source repo); empty for learned ones.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    /// Alternative phrasings of the lesson for search (facets.rs): the concept without names, the symptom,
    /// the action, the consequence, German, the identifiers as aliases. Each is its own BM25 document
    /// (conscience.rs `rank`); never shown to a drone. Empty for lessons learned before facets existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facets: Vec<String>,
    /// Who should hear the lesson (reach.rs): empty for the team, `repo` for its repo only, `personal`
    /// for a lesson in the store's local-only `personal.jsonl`, and for the tombstone that withdrew it
    /// from `lessons.jsonl`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reach: String,
}

fn other_area() -> String {
    trust::OTHER.into()
}

pub fn home() -> PathBuf {
    ENTERED.with_borrow(|e| e.as_ref().map(|e| e.home.clone())).unwrap_or_else(env_home)
}

/// The store the environment names: `BORG_HOME`, else `~/.local/share/borg`.
fn env_home() -> PathBuf {
    std::env::var("BORG_HOME").map_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/borg"), PathBuf::from)
}

/// A store as [`in_store`] enters it on one thread: its home and its sessions' state directory.
#[derive(Clone, Debug)]
pub(crate) struct Entered {
    home: PathBuf,
    state: PathBuf,
}

thread_local! {
    /// The store this thread entered ([`enter`]); None: the environment's. Per thread, never the
    /// process's environment: entering a store changes nothing another thread reads.
    static ENTERED: std::cell::RefCell<Option<Entered>> = const { std::cell::RefCell::new(None) };
}

/// The store this thread entered, for the threads a step in it starts ([`enter`]).
pub(crate) fn entered() -> Option<Entered> {
    ENTERED.with_borrow(Clone::clone)
}

/// The state directory of the store this thread entered (hook.rs `state_file` reads it before
/// `BORG_STATE`); None outside one.
pub(crate) fn entered_state() -> Option<PathBuf> {
    ENTERED.with_borrow(|e| e.as_ref().map(|e| e.state.clone()))
}

/// Enters the store `store` on this thread (None: the environment's) until the returned guard drops:
/// [`home`] and hook.rs `state_file` read it. The thread's earlier store is back then, a panic
/// included. For a thread that a step in a store starts ([`entered`]).
#[must_use = "the store is left when the guard drops"]
pub(crate) fn enter(store: Option<Entered>) -> Left {
    Left(ENTERED.replace(store))
}

/// Puts the thread's earlier store back when dropped ([`enter`]).
pub(crate) struct Left(Option<Entered>);

impl Drop for Left {
    fn drop(&mut self) {
        ENTERED.set(self.0.take());
    }
}

/// The state directory of the store `home`: `BORG_STATE` when it names a directory of its own (set,
/// and not the environment's store's `state/`, which is what a hook derives, hook.rs `enter`, and a
/// `borg learn` it starts inherits), else `home/state`. Where every session of the store keeps its state
/// files, whichever store the environment names.
pub(crate) fn state_of(home: &Path) -> PathBuf {
    std::env::var_os("BORG_STATE").filter(|s| !s.is_empty() && Path::new(s) != env_home().join("state")).map_or_else(|| home.join("state"), PathBuf::from)
}

/// `f` on this thread in the store `home` entered ([`enter`]): [`home`] is it and hook.rs `state_file`
/// is in its state directory ([`state_of`]), whichever store the environment names. The environment
/// itself is never changed: another thread, and a process `f` starts, still read the one it names.
pub(crate) fn in_store<T>(home: &Path, f: impl FnOnce() -> T) -> T {
    let _left = enter(Some(Entered { home: home.to_path_buf(), state: state_of(home) }));
    f()
}

/// The session-end judge (hook.rs `judge_session`) of `session` in the store `home` ([`in_store`], the
/// judge's workers included): its lessons, its state files and its outcome log. How many lessons it
/// judged.
#[must_use]
pub fn judge_in(home: &Path, session: &str) -> usize {
    in_store(home, || crate::hook::judge_session(session))
}

/// The stores of `cfg` under the root store `root` (the root and each collective's) whose settle
/// (`learn_unlocked`) may have a session to settle at `now` ([`may_settle`]): those a `borg learn`
/// learns too, wherever it runs, so an idle session of a harness with no end event (Antigravity) gets
/// its session-end judge in its own store without waiting for a learn of that store.
/// O(stores) stats and reads of each store's settle mark, plus each outcome log's records appended since
/// its store's last settle.
#[must_use]
pub fn idle_stores(cfg: Option<&crate::collective::Config>, root: &Path, now: i64) -> Vec<PathBuf> {
    let collectives = cfg.into_iter().flat_map(|c| &c.collectives).map(|c| crate::collective::store(root, &c.name));
    std::iter::once(root.to_path_buf()).chain(collectives).filter(|home| may_settle(home, now)).collect()
}

/// Whether the settle of the store `home` may have a session to settle at `now`, cheapest first: by its
/// last settle's mark ([`SettleMark`]) when the outcome log is as it was then, or only grew; else by the
/// settle's own idle test without what only a learn knows (its pending episodes, a held lock), which
/// reads the log whole. The mark's due time is a lower bound and a new record can only bring it
/// forward ([`tail_due`]), so a store left out has nothing to settle yet.
fn may_settle(home: &Path, now: i64) -> bool {
    let path = outcome::path_beside(&home.join("lessons.jsonl"));
    let Some(log) = LogMark::of(&path) else { return false };
    match SettleMark::read(home) {
        Some(m) if log == m.log => m.due <= now,
        Some(m) if log.len > m.log.len => m.due <= now || tail_due(&path, m.log.len) <= now,
        _ => {
            let state = state_of(home);
            let outcomes = outcome::read(&path);
            outcome::idle_sessions(&outcomes, &HashMap::new(), now).into_iter().any(|s| !open(&crate::hook::state_file_in(&state, s), now))
        }
    }
}

/// The earliest a record of the outcome log `path` past its first `from` bytes can make a session idle:
/// the time of a record that opens one (`outcome::opens`: an ask, a placebo's delivery) plus
/// `outcome::IDLE_MS`, the soonest of them; `i64::MAX` for none (a settle's own records, verdicts and
/// ends open nothing). One streaming pass over those lines, only `kind`, `route` and `ms` decoded,
/// borrowed.
fn tail_due(path: &Path, from: u64) -> i64 {
    use std::io::{BufRead as _, Seek as _};
    #[derive(Deserialize)]
    struct Opener<'a> {
        #[serde(borrow, default)]
        kind: Cow<'a, str>,
        #[serde(borrow, default)]
        route: Cow<'a, str>,
        #[serde(default)]
        ms: i64,
    }
    let Ok(mut f) = std::fs::File::open(path) else { return i64::MAX };
    if f.seek(std::io::SeekFrom::Start(from)).is_err() {
        return i64::MIN;
    }
    let mut due = i64::MAX;
    for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        if let Ok(r) = serde_json::from_str::<Opener>(&line)
            && outcome::opens(&r.kind, &r.route)
        {
            due = due.min(r.ms.saturating_add(outcome::IDLE_MS));
        }
    }
    due
}

/// An outcome log's length and modification time (ms): unchanged when both are, grown when longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LogMark {
    len: u64,
    modified: i64,
}

impl LogMark {
    /// The log at `path` as it is now; None without one.
    fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        let modified =
            m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        Some(LogMark { len: m.len(), modified })
    }
}

/// Protocol: the file beside a store's outcome log where its settle (`learn_unlocked`) leaves its mark.
const SETTLE_MARK: &str = "outcomes.settle";

/// What a store's last settle knew: its outcome log as it read it ([`LogMark`], before the settle's own
/// records), and the earliest time its settle may next have a session to settle from those records
/// (`i64::MAX`: none open). One line, `<len> <modified> <due>`.
#[derive(Debug, PartialEq, Eq)]
struct SettleMark {
    log: LogMark,
    due: i64,
}

impl SettleMark {
    fn read(home: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(home.join(SETTLE_MARK)).ok()?;
        let mut f = text.split_whitespace().map(str::parse::<i64>);
        let (len, modified, due) = (f.next()?.ok()?, f.next()?.ok()?, f.next()?.ok()?);
        Some(SettleMark { log: LogMark { len: u64::try_from(len).ok()?, modified }, due })
    }

    /// Written whole; a reader that finds it torn or missing tests the log itself ([`may_settle`]).
    fn write(&self, home: &Path) {
        let _ = std::fs::write(home.join(SETTLE_MARK), format!("{} {} {}\n", self.log.len, self.log.modified, self.due));
    }
}

pub(crate) fn append_jsonl<T: Serialize>(path: &Path, v: &T) -> std::io::Result<()> {
    append_line(path, &serde_json::to_string(v)?)
}

/// Appends `line` and its newline in one write, under the store's write fence (fence.rs `append`: an
/// erase never runs during it, and one that holds the fence past the wait makes it fail, unwritten).
/// For a file `borg memory forget` rewrites (forget.rs module doc "Where"); [`append_line_unfenced`]
/// for any other. Under `O_APPEND` one write lands whole; `writeln!` makes two (the record, then "\n"), so
/// two writers at once (two drones on one store) can leave `{A}{B}\n\n`, and every reader drops both
/// unparseable records without a word.
pub(crate) fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    crate::fence::append(path, &with_end(line))
}

/// [`append_line`] without the write fence, for a file no erase rewrites (the messages, the hand-off
/// log, the mesh's sessions, the pools, the ids `borg learn` set aside): an erase never makes it wait or
/// skip. The messages are synced, and the mesh's quarantine rewrites them: their writers append under
/// the log's lock (msg.rs `store`), which the quarantine takes too.
pub(crate) fn append_line_unfenced(path: &Path, line: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(&with_end(line))
}

/// `line` and its newline, as one buffer for one write.
fn with_end(line: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(line.len() + 1);
    bytes.extend_from_slice(line.as_bytes());
    bytes.push(b'\n');
    bytes
}

fn read_jsonl<T: for<'de> Deserialize<'de>>(path: &Path) -> Vec<T> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The episodes of the `episodes.jsonl` at `path` by id, the first line of each; read line by line.
pub fn episodes_of(path: &Path) -> HashMap<String, Episode> {
    use std::io::BufRead;
    let mut out = HashMap::new();
    let Ok(f) = std::fs::File::open(path) else { return out };
    for e in std::io::BufReader::new(f).lines().map_while(Result::ok).filter_map(|l| serde_json::from_str::<Episode>(&l).ok()) {
        out.entry(e.id.clone()).or_insert(e);
    }
    out
}

/// False when BORG_LEARN=off (eval drones): nothing is captured or recorded.
pub fn learning() -> bool {
    std::env::var("BORG_LEARN").as_deref() != Ok("off")
}

/// The engineer working in `cwd`: their git user.email, empty when unknown.
pub fn engineer(cwd: &str) -> String {
    if cwd.is_empty() {
        return String::new();
    }
    Command::new("git")
        .args(["-C", cwd, "config", "user.email"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The engineer working in `cwd` and their name: git user.email and user.name, read in one call;
/// each empty when unknown.
pub fn identity(cwd: &str) -> (String, String) {
    if cwd.is_empty() {
        return (String::new(), String::new());
    }
    Command::new("git")
        .args(["-C", cwd, "config", "--get-regexp", r"^user\.(email|name)$"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| identity_of(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// The email and name `git config --get-regexp` printed (`key value` lines; the last of a key wins, as
/// git reads it).
fn identity_of(text: &str) -> (String, String) {
    let (mut email, mut name) = (String::new(), String::new());
    for (k, v) in text.lines().filter_map(|l| l.split_once(' ')) {
        match k {
            "user.email" => email = v.trim().to_string(),
            "user.name" => name = v.trim().to_string(),
            _ => {}
        }
    }
    (email, name)
}

/// Records the hook's episode `e` in this session's store (`record_episode_locked`).
///
/// # Errors
/// When the episode cannot be appended.
pub fn record_episode(e: &Episode) -> std::io::Result<()> {
    record_episode_locked(&home(), e)
}

/// `record_episode_in` under the store's `episodes.jsonl` lock (live.rs `locked`): a `borg move` of a
/// repo's evidence rewrites that file under the lock, and an append landing between its read and its
/// rename would be lost. Contended only by those moves and the captures that also lock it; uncontended,
/// one lock taken on a path that writes anyway.
///
/// # Errors
/// When the episode cannot be appended.
pub fn record_episode_locked(store: &Path, e: &Episode) -> std::io::Result<()> {
    std::fs::create_dir_all(store)?;
    crate::live::fenced(&store.join("episodes.jsonl"), || record_episode_in(store, e))
}

/// `record_episode` into `store` (the end-of-session job writes to the route's store).
///
/// # Errors
/// When the episode cannot be appended.
pub fn record_episode_in(store: &Path, e: &Episode) -> std::io::Result<()> {
    append_jsonl(&store.join("episodes.jsonl"), e)?;
    count_correction(store, e);
    Ok(())
}

/// `record_episode_in` for an episode its caller checked against the store's erases before, outside
/// the fence (notes/regret.rs `Held`, read once for many): under the store's write fence and the lock
/// of its `episodes.jsonl` (live.rs `fenced`) the erases are looked at again (forget.rs
/// `Erased::current`: a stat of its files when none changed), as `Known::holds` matches an erased
/// episode. One erased meanwhile is neither appended nor counted, and `then` (the caller's own
/// statistics event) does not run; otherwise `then` runs under the same fence. Whether it was appended.
///
/// # Errors
/// The fence's (an erase held it past this process's wait: nothing written) or the append's.
pub fn record_unerased_in(store: &Path, e: &Episode, then: impl FnOnce()) -> std::io::Result<bool> {
    if !crate::evolution::learning_allowed() {
        return Ok(false);
    }
    std::fs::create_dir_all(store)?;
    crate::live::fenced(&store.join("episodes.jsonl"), || {
        if !crate::evolution::learning_allowed() {
            return Ok(false);
        }
        let said = crate::forget::Said { session: &e.session, ms: e.ms, words: words_key(&e.correction), prompt: prompt_episode(e) };
        if crate::forget::Erased::current(store).holds_key(&e.id, &said, e.via == ANSWER) {
            return Ok(false);
        }
        record_episode_in(store, e)?;
        then();
        Ok(true)
    })
}

/// A correction in the usage statistics: a rejected tool call, a pushback, an answer to the agent's question
/// (`why` [`ANSWER`], rolled up apart from the corrections, stats.rs `fold`) or a regret, with a short excerpt.
pub fn count_correction(store: &Path, e: &Episode) {
    // A veto counts itself (`stats::VETO`, veto.rs).
    if e.kind == crate::veto::KIND {
        return;
    }
    let snippet = crate::stats::excerpt(&e.correction, crate::stats::FEED_CHARS);
    let (why, text) = match &e.rejected_tool {
        _ if e.kind == regret::KIND => ("regret", snippet),
        _ if e.via == ANSWER => (ANSWER, snippet),
        Some(tool) => ("rejected_tool", format!("{tool}: {snippet}")),
        None => ("pushback", snippet),
    };
    crate::stats::count(store, crate::stats::CORRECTION, &e.session, |ev| {
        ev.ms = e.ms;
        ev.engineer.clone_from(&e.engineer);
        ev.repo.clone_from(&e.repo);
        ev.why = why.into();
        ev.text = text;
        ev.source = crate::stats::source(&e.harness, &e.harness_version);
    });
}

/// The lessons of the store `home` as this engineer has them: `lessons.jsonl` with the store's personal
/// lessons (reach.rs `PERSONAL_FILE`) over it, a personal version winning over the team one of its id
/// (the tombstone that withdrew it). For counts and "learned" (`learned_episodes`); `borg status`.
pub fn store_lessons(home: &Path) -> Vec<Lesson> {
    let mine = crate::reach::personal_lessons(home);
    let mut all: Vec<Lesson> = lessons(&home.join("lessons.jsonl")).into_iter().filter(|l| !mine.iter().any(|m| m.id == l.id)).collect();
    all.extend(mine);
    all.sort_by_key(|l| l.origin_ms);
    all
}

/// The episodes the store `home` has folded into a lesson, team or personal (tombstones included: they
/// keep their episodes), and the ones it erased (forget.rs): never learned again.
pub fn learned_episodes(home: &Path) -> HashSet<String> {
    let team = lessons(&home.join("lessons.jsonl"));
    done_of(home, team.into_iter().chain(crate::reach::personal_all(home)).flat_map(|l| l.episodes))
}

/// The episodes `listed` (by a store's lessons, tombstones included), and the ones the store `home`
/// erased (forget.rs): what `borg learn` never learns again.
fn done_of(home: &Path, listed: impl IntoIterator<Item = String>) -> HashSet<String> {
    let mut out: HashSet<String> = listed.into_iter().collect();
    out.extend(crate::forget::Erased::read(home).episodes);
    out
}

/// The latest version of every lesson (of one version, the last line), by origin; lessons of one origin in
/// the order of their first line (`latest`).
pub fn lessons(path: &Path) -> Vec<Lesson> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut v: Vec<Lesson> = latest(&text, |l| serde_json::from_str(l).ok()).map(|(_, l)| l).collect();
    v.sort_by_key(|l| l.origin_ms);
    v
}

/// Each lesson's latest `version` and `repo`, by id: what `lessons` gives of them, without building the
/// rest of each `Lesson` (borg-web's Lessons page).
pub fn stored(path: &Path) -> HashMap<String, (u32, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    latest(&text, |l| serde_json::from_str::<Stored>(l).ok()).map(|(id, s)| (id.into_owned(), (s.version, s.repo.into_owned()))).collect()
}

/// The latest line of each id in the lessons `text` that `parse` takes, in the order of the ids' first
/// lines. Each line's `id` and `version` are read first (`jsonl::lead`), and an id's lines are then tried
/// newest version first, of one version the last line first, so only the winner is parsed whole (a
/// latest line that is no `Lesson` gives way to the next).
fn latest<'a, T>(text: &'a str, parse: impl Fn(&'a str) -> Option<T>) -> impl Iterator<Item = (Cow<'a, str>, T)> {
    let head = |l| match crate::jsonl::lead(l, ["id", "version"])? {
        [crate::jsonl::Scalar::Str(id), version] => Some((id, u32::try_from(version.as_u64()?).ok()?)),
        _ => None,
    };
    crate::jsonl::by_id(text, head).into_iter().filter_map(move |(id, mut lines)| {
        lines.reverse();
        lines.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
        lines.iter().find_map(|(_, l)| parse(l)).map(|t| (id, t))
    })
}

/// A lesson line as `stored` reads it: every field of `Lesson` with its type, so it takes exactly the
/// lines `Lesson` takes, but checked in place (`jsonl::Str`, `Each`, `Valid` for a `Value`) and only
/// `version` and `repo` kept. A field added to `Lesson` is added here.
#[derive(Deserialize)]
#[expect(dead_code, reason = "the fields but version and repo are only checked, as `Lesson` checks them")]
struct Stored<'a> {
    id: Str,
    origin_ms: i64,
    #[serde(borrow)]
    repo: Cow<'a, str>,
    question: Str,
    situations: Each<Str>,
    consequence: Str,
    support: u32,
    episodes: Each<Str>,
    history: Each<Valid>,
    version: u32,
    #[serde(default)]
    engineers: Each<Str>,
    #[serde(default)]
    joined: Entries<Str, i64>,
    #[serde(default)]
    area: Str,
    #[serde(default)]
    supersedes: Each<Str>,
    #[serde(default)]
    source: Str,
    #[serde(default)]
    scope: Each<Str>,
    #[serde(default)]
    overrides: Str,
    #[serde(default)]
    origin: Str,
    #[serde(default)]
    facets: Each<Str>,
    #[serde(default)]
    reach: Str,
}

/// The correction prompt's opening.
const OPENING: &str = "An engineer corrected a coding agent. Decide whether the correction expresses a reusable engineering \
lesson: a critical concern about quality, design, correctness, reuse, spec conformance or root cause that this engineer would \
plausibly raise again about similar future work. Operational remarks (\"still working?\", \"stop\", \"push\", \"restart\") are NOT lessons.";

/// Who should hear a lesson: shared by the correction and the regret prompt.
const REACH_RULES: &str = "Then decide its reach: who should hear it. Ask: would a teammate working on the same code get this correction too?
- personal: how this one engineer likes the agent to work with them, not a property of the code: commit message style \
or length, AI attribution or co-author trailers, whether and when to commit, push, branch or open a PR, what to stage, \
how to report or ask, language and tone, their own tooling habits.
- repo: a convention of the repo it happened in that other repos do not share (its branch or deploy workflow, a tool \
or command it mandates).
- team: everything else: an engineering concern about the code, design, correctness or verification.";

const FIELDS: &str = "If it is a lesson, write:
- question: ONE question the agent should ask itself next time, general enough to transfer, keeping the technical substance;
- situations: 1-3 lines, each `<action> on/in <kind of state or component> [under <condition>]`, without project/class names;
- consequence: one line, what goes wrong or what the engineer requires instead;";

/// The last field of either prompt.
const AREA: &str = "- area: the one kind of concern: concurrency, spec-conformance, reuse-existing, architecture-boundary, verification, minimality, \
protocol-correctness, data-source, security, dependency-version, scope, or other if none fits.";

/// Merging and superseding: shared by the correction and the regret prompt.
const MERGE_RULES: &str = "Existing lessons that may express the same concern are listed. If one of them IS the same concern (the same kind of mistake) \
and agrees with this correction, set same_as to its id and write the merged, improved wording in question/situations/consequence. \
Otherwise same_as is empty.

If this correction contradicts or replaces a listed lesson (in the same situation it requires something different or the \
opposite, e.g. the engineer reversed an earlier correction), list that lesson's id in supersedes; never the same_as lesson. \
Otherwise supersedes is empty.";

/// The prompt for one episode: a correction's, a veto's (veto.rs) or a regret's (regret.rs).
fn episode_prompt(e: &Episode, listed: &[String]) -> String {
    let existing = if listed.is_empty() { "(none)".into() } else { listed.join("\n") };
    if e.kind == crate::veto::KIND {
        let agent = if e.agent.trim().is_empty() { "(not available)" } else { e.agent.as_str() };
        return format!(
            "{}\n\n{REACH_RULES}\n\n{FIELDS}\n{AREA}\n{}\n\n{MERGE_RULES}\n\n## Task the agent had\n{}\n\n## What the agent proposed (excerpt)\n{agent}\n\n## Engineer's veto\n{}\n\n## Existing lessons\n{existing}\n",
            crate::veto::OPENING,
            crate::veto::INVARIANT,
            e.task.chars().take(EXCERPT_CHARS).collect::<String>(),
            e.correction,
        );
    }
    if let Some(r) = e.regret.as_ref().filter(|_| e.kind == regret::KIND) {
        let (head, sections) = (regret::head(r), regret::sections(r, &e.task));
        let (reach, merge) = (regret::neutral(REACH_RULES), regret::neutral(MERGE_RULES));
        return format!("{head}\n\n{reach}\n\n{}\n{AREA}\n\n{merge}\n\n{sections}## Existing lessons\n{existing}\n", regret::FIELDS);
    }
    format!(
        "{OPENING}\n\n{REACH_RULES}\n\n{FIELDS}\n{AREA}\n\n{MERGE_RULES}\n\n## Task the agent had\n{}\n\n## What the agent proposed (excerpt)\n{}\n{}\n\n## Engineer's correction\n{}\n\n## Existing lessons\n{existing}\n",
        e.task.chars().take(EXCERPT_CHARS).collect::<String>(),
        e.agent,
        if e.via == ANSWER { ANSWERED } else { e.rejected_tool.as_deref().unwrap_or("") },
        e.correction,
    )
}

/// Under an answer's proposal (the agent's own questions): what makes an answer a lesson.
const ANSWERED: &str = "(The agent asked these questions; the correction below is the engineer's answer. An answer that only picks \
what fits this one task is NOT a lesson; one that states a rule, a preference or a reason that holds beyond it is.)";

fn schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": {
        "is_lesson": {"type": "boolean"}, "question": {"type": "string"},
        "situations": {"type": "array", "items": {"type": "string"}}, "consequence": {"type": "string"},
        "same_as": {"type": "string"}, "area": {"type": "string", "enum": trust::AREAS},
        "supersedes": {"type": "array", "items": {"type": "string"}},
        "reach": {"type": "string", "enum": ["team", "repo", "personal"]}},
        "required": ["is_lesson", "question", "situations", "consequence", "same_as", "area", "supersedes", "reach"]})
}

/// `schema` plus the invariant a veto's reason may name (veto.rs).
fn veto_schema() -> Value {
    let mut s = schema();
    s["properties"]["invariant"] = json!({"type": "string"});
    if let Some(r) = s["required"].as_array_mut() {
        r.push(json!("invariant"));
    }
    s
}

/// The answer schema for `prompt`: a veto's prompt (it starts with `veto::OPENING`) gets the invariant
/// field; correction and regret calls stay as they were.
pub fn schema_for(prompt: &str) -> Value {
    if prompt.starts_with(candidates::OPENING) {
        return candidates::schema();
    }
    if prompt.starts_with(crate::veto::OPENING) { veto_schema() } else { schema() }
}

/// The model call failed (quota, rate limit, not logged in, network, malformed answer): unlike a
/// verdict of "not a lesson", the episode stays waiting and a later `borg learn` retries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskFailed;

/// The model's verdict on an episode that is a lesson.
struct Answer {
    question: String,
    situations: Vec<String>,
    consequence: String,
    area: String,
    reach: String,
    same_as: String,
    supersedes: Vec<String>,
    /// A veto's invariant (veto.rs); empty for every other episode, and when the model named none.
    invariant: String,
}

impl Answer {
    /// `Ok(None)` not a lesson; `Err` no usable verdict.
    fn parse(v: &Value) -> Result<Option<Answer>, AskFailed> {
        match v["is_lesson"].as_bool() {
            Some(true) => {}
            Some(false) => return Ok(None),
            None => return Err(AskFailed),
        }
        let strs = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>();
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let question = v["question"].as_str().filter(|q| !q.trim().is_empty()).ok_or(AskFailed)?.to_string();
        let reach = v["reach"].as_str().filter(|r| [crate::reach::REPO, crate::reach::PERSONAL].contains(r)).unwrap_or_default();
        Ok(Some(Answer {
            question,
            situations: strs("situations"),
            consequence: text("consequence"),
            area: trust::area(v["area"].as_str().unwrap_or_default()).to_string(),
            reach: reach.to_string(),
            same_as: text("same_as"),
            supersedes: strs("supersedes"),
            invariant: text("invariant"),
        }))
    }
}

/// The lessons most like an episode that the learn prompt offers for merging (`similar`). Baseline:
/// the count since 0.1.0, never evaluated, the reference a later value is compared against. A duplicate
/// ranked below it is not offered, so its episode can become a second lesson instead of a merge.
const MERGE_CANDIDATES: usize = 5;

/// The library's lessons most like the episode (at most `MERGE_CANDIDATES`), offered for merging.
fn similar<'a>(e: &Episode, library: &'a [Lesson]) -> Vec<&'a Lesson> {
    let as_challenges: Vec<Challenge> = library
        .iter()
        .map(|l| Challenge {
            id: l.id.clone(),
            origin_ms: l.origin_ms,
            question: format!("{} {}", l.question, l.situations.join(" ")),
            situations: l.situations.clone(),
            consequence: l.consequence.clone(),
            // A superseded lesson is not offered for merging; its live successor is, in its place. A
            // re-reversal then contradicts the successor and becomes a new lesson superseding it.
            supersedes: l.supersedes.clone(),
            engineers: l.engineers.clone(),
            source: l.source.clone(),
            ..Default::default() // similarity for merging is about meaning, not usefulness or trust
        })
        .collect();
    let query = format!("{} {} {}", e.task, e.agent, e.correction);
    conscience::select(&as_challenges, &query, MERGE_CANDIDATES).iter().filter_map(|c| library.iter().find(|l| l.id == c.id)).collect()
}

/// `old` with the episode merged in: the new wording, the old one kept in `history`.
fn merged(old: &Lesson, e: &Episode, a: Answer, mut supersedes: Vec<String>) -> Lesson {
    let mut history = old.history.clone();
    history.push(json!({"question": old.question, "consequence": old.consequence, "version": old.version}));
    let mut episodes = old.episodes.clone();
    episodes.push(e.id.clone());
    let (mut engineers, mut joined) = (old.engineers.clone(), old.joined.clone());
    // Emails compare case-insensitively; an alias (collective.rs "Engineers") is stored as
    // its raw email and mapped when read, so the store never depends on this machine's config.
    let same = |x: &String| x.trim().to_lowercase() == e.engineer.trim().to_lowercase();
    if !e.engineer.trim().is_empty() && !engineers.iter().any(same) {
        engineers.push(e.engineer.clone());
        joined.insert(e.engineer.clone(), e.ms);
    }
    for id in old.supersedes.iter().rev() {
        if !supersedes.contains(id) {
            supersedes.insert(0, id.clone());
        }
    }
    Lesson {
        question: a.question,
        situations: a.situations,
        consequence: a.consequence,
        support: old.support + 1,
        episodes,
        history,
        version: old.version + 1,
        engineers,
        joined,
        area: a.area,
        supersedes,
        // New wording: the old facets describe the old wording; `borg learn` generates new ones.
        facets: Vec::new(),
        reach: scoped(&old.repo, crate::reach::narrower(&old.reach, &a.reach)),
        ..old.clone()
    }
}

/// The id of the lesson learned from the episode `episode` alone: `L` + the episode's id.
pub(crate) fn lesson_id(episode: &str) -> String {
    format!("L{episode}")
}

/// A new lesson from the episode alone.
fn fresh(e: &Episode, a: Answer, supersedes: Vec<String>) -> Lesson {
    Lesson {
        id: lesson_id(&e.id),
        origin_ms: e.ms,
        repo: e.repo.clone(),
        question: a.question,
        situations: a.situations,
        consequence: a.consequence,
        support: 1,
        episodes: vec![e.id.clone()],
        version: 1,
        engineers: Some(e.engineer.clone()).filter(|x| !x.is_empty()).into_iter().collect(),
        area: a.area,
        supersedes,
        reach: scoped(&e.repo, &a.reach),
        ..Lesson::default()
    }
}

/// `reach` for a lesson of `repo`: one repo's reach needs a repo to be delivered in (reach.rs
/// `deliverable`), so a lesson of none (a `borg correct` without `--repo`) is the team's instead of
/// heard nowhere.
fn scoped(repo: &str, reach: &str) -> String {
    if reach == crate::reach::REPO && repo.trim().is_empty() { String::new() } else { reach.to_string() }
}

/// Generalise one episode against the existing library (the merge targets: team and personal lessons, no
/// tombstone): `Ok(Some)` a new lesson or a merged version of an existing one, `Ok(None)` not a lesson,
/// `Err` no verdict. `ask` performs the model call
/// (injectable for tests). A regret (regret.rs) gets its own prompt, the same verdict.
///
/// # Errors
/// `AskFailed` when the model gave no usable verdict.
pub fn generalise(e: &Episode, library: &[Lesson], ask: &dyn Fn(&str) -> Option<Value>) -> Result<Option<Lesson>, AskFailed> {
    generalise_with(e, library, ask).map(|o| o.map(|(l, _)| l))
}

/// `generalise`, with the invariant a veto's answer named (empty otherwise).
///
/// # Errors
/// `AskFailed` when the model gave no usable verdict.
pub fn generalise_with(e: &Episode, library: &[Lesson], ask: &dyn Fn(&str) -> Option<Value>) -> Result<Option<(Lesson, String)>, AskFailed> {
    generalise_among(e, &similar(e, library), ask)
}

/// `generalise_with`, against the lessons `similar` the prompt lists (`similar` of the library).
fn generalise_among(e: &Episode, similar: &[&Lesson], ask: &dyn Fn(&str) -> Option<Value>) -> Result<Option<(Lesson, String)>, AskFailed> {
    let listed: Vec<String> = similar.iter().map(|l| format!("[{}] {} -> {}", l.id, l.question, l.consequence)).collect();
    let Some(a) = Answer::parse(&ask(&episode_prompt(e, &listed)).ok_or(AskFailed)?)? else { return Ok(None) };
    let same_as = similar.iter().find(|l| a.same_as == l.id);
    // Only lessons the model was shown can be superseded, and never the one it merges into.
    let supersedes: Vec<String> =
        a.supersedes.iter().filter(|id| similar.iter().any(|l| &l.id == *id) && same_as.is_none_or(|m| &m.id != *id)).cloned().collect();
    let invariant = a.invariant.trim().to_string();
    Ok(Some((
        match same_as {
            Some(old) => merged(old, e, a, supersedes),
            None => fresh(e, a, supersedes),
        },
        invariant,
    )))
}

/// One structured call to the drone's model (runner.rs picks claude, omp or opencode).
pub fn ask_claude(prompt: &str) -> Option<Value> {
    let purpose = if prompt.starts_with(candidates::OPENING) { "classify" } else { crate::stats::purpose() };
    ask_model_for(purpose, prompt, &schema_for(prompt)).map(|(v, _)| v)
}

/// The model call behind `ask_claude`, for any JSON schema: the structured answer and its cost in USD
/// (None when the CLI reported none). `BORG_LEARN_MODEL` picks the model, `runner::choose` the CLI.
pub fn ask_model(prompt: &str, schema: &Value) -> Option<(Value, Option<f64>)> {
    ask_model_for(crate::stats::purpose(), prompt, schema)
}

/// `ask_model`, its `MODEL_CALL` event counted under `purpose` instead of the process's (a learn run's
/// cues, cues.rs, are `cues`).
pub fn ask_model_for(purpose: &str, prompt: &str, schema: &Value) -> Option<(Value, Option<f64>)> {
    ask_model_in(&home(), purpose, prompt, schema)
}

/// `ask_model_for`, its `MODEL_CALL` event counted in the statistics of the store `store` (`borg memory
/// reword --store` on a copy: the copy's) instead of the live home's.
pub fn ask_model_in(store: &Path, purpose: &str, prompt: &str, schema: &Value) -> Option<(Value, Option<f64>)> {
    if !crate::evolution::learning_allowed() {
        return None;
    }
    let started = std::time::Instant::now();
    let answer = call_model(prompt, schema);
    if !crate::evolution::learning_allowed() {
        return None;
    }
    crate::stats::count(store, crate::stats::MODEL_CALL, "", |ev| {
        ev.why = purpose.into();
        ev.usd = answer.as_ref().and_then(|(_, c)| *c).unwrap_or(0.0);
        ev.dur_ms = started.elapsed().as_millis() as u64;
        if answer.is_none() {
            ev.text = "no answer".into();
        }
    });
    answer
}

fn call_model(prompt: &str, schema: &Value) -> Option<(Value, Option<f64>)> {
    let candidates = crate::runner::choose(std::env::var("BORG_LEARN_MODEL").ok().as_deref());
    crate::runner::structured(&candidates, prompt, schema, learn_timeout())
}

/// How long one learn-side model call may take (`BORG_LEARN_TIMEOUT_S`, default 300 s; the cues', facets'
/// and `borg memory reword`'s calls too): it runs in
/// the background, but a hung runner must not keep `borg learn` alive forever.
pub(crate) fn learn_timeout() -> std::time::Duration {
    std::time::Duration::from_secs(std::env::var("BORG_LEARN_TIMEOUT_S").ok().and_then(|v| v.parse().ok()).unwrap_or(300))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// `borg learn [--session ID]`: generalise every episode not yet folded into a lesson.
/// `--session` is given when that session ended: its asked lessons and the placebos the judge never
/// reached are then settled. Any run also settles sessions idle for a day, so a missing `end` hook does
/// not bias the outcomes.
/// Returns (new lessons, merges, episodes still waiting: the model gave no verdict, or an erase during
/// the call kept its answer out).
pub fn learn_pending(session: Option<&str>, ask: &dyn Fn(&str) -> Option<Value>) -> (usize, usize, usize) {
    learn_in(&home(), session, ask, learning(), now_ms())
}

/// `learn_pending` on the store in `home`. With `track`, outcomes of asked lessons are recorded
/// (outcome.rs): a merge into a lesson asked earlier in the episode's session, and a lesson asked
/// earlier that the new one supersedes, are `asked_then_corrected` (`outcome::contradicted`); at the end of `session`, and in every session idle for
/// `outcome::IDLE_MS` at `now`, the other asked lessons are `asked_not_corrected`. So any run
/// settles, not only the `end` hook's; a session it skipped episodes of is not settled as idle.
/// Only a "not a lesson" verdict is recorded as skipped: an episode whose model call failed stays
/// waiting (and its session unsettled) for the next run, as does one whose answer an erase during the
/// call kept out, and after `MAX_FAILURES` failures in a row the run stops asking. Returns (new
/// lessons, merges, episodes still waiting).
pub fn learn_in(home: &Path, session: Option<&str>, ask: &dyn Fn(&str) -> Option<Value>, track: bool, now: i64) -> (usize, usize, usize) {
    LearnRun { home, session, track, now }.reporting(ask, &mut |_| {})
}

/// A progress line on stderr: `[12/104 · 18 s · ~28 min left] new lesson L…: <question>`.
fn print_step(st: Step) {
    let left = (st.total - st.done) as f64 * st.secs / 60.0;
    let mut v: String = st.verdict.chars().take(110).collect();
    if v.len() < st.verdict.len() {
        v.push('…');
    }
    eprintln!("[{}/{} · {:.0} s · ~{:.0} min left] {v}", st.done, st.total, st.secs, left);
}

/// One model verdict during a learn run, for a progress line: the episode's place among those this
/// run asks about (`done` of `total`), and what came of it.
pub struct Step<'a> {
    pub done: usize,
    pub total: usize,
    pub verdict: &'a str,
    pub secs: f64,
}

/// Whether a veto's lesson, placed as `placed`, proposes its `invariant` as a constraint: only a team
/// lesson; a personal one never does, a preference being no invariant.
fn proposes(placed: &crate::reach::Placed, invariant: &str) -> bool {
    matches!(placed, crate::reach::Placed::Here(_)) && !invariant.trim().is_empty()
}

/// False when BORG_REGRET_CREDIT=off: a regret no longer counts against the lessons asked before the
/// decision (`credit_regrets`).
pub fn regret_credit() -> bool {
    std::env::var("BORG_REGRET_CREDIT").as_deref() != Ok("off")
}

/// Crediting a session's own green test runs on (`outcome::tested`): learning is, and BORG_TEST_CREDIT is
/// not `off` (an eval's frozen arm).
pub fn test_credit() -> bool {
    learning() && std::env::var("BORG_TEST_CREDIT").as_deref() != Ok("off")
}

/// Each regret episode generalised into a lesson of this store (`library`, as stored: a lesson placed in
/// a private store is not in it) blames the lessons asked in its deciding session before the decision
/// (`outcome::regretted`). Runs over every such episode on every run, so regrets learned before this
/// existed are credited once too; the (cause, lesson) key keeps it idempotent. A regret the model judged
/// "not a lesson", one still waiting, and one without `decision_ms` credit nothing. For a review regret
/// the deciding session is the episode's own: a lesson `contradicted` already marked corrected there is
/// not blamed twice.
///
/// Indexed once per run, so a run costs one pass over the log and the library plus each deciding
/// session's own records: `regretted` reads only the deciding session's records, and a regret's credits
/// carry that session too.
///
/// A regret is also a correction of the deciding session's work: the lesson it was folded into, and the
/// lessons that one supersedes, if a graded check of that session found them applying before the
/// decision and the session never asked them, were questions needed and not asked
/// (`applied_then_corrected`, `outcome::missed`, at the decision's time and with the regret as `cause`),
/// as for a correction merged into a lesson. These misses are recorded with `credit` off too: they blame
/// no lesson asked.
fn credit_regrets(regrets: &[Episode], library: &[Lesson], outcomes: &mut Vec<outcome::Outcome>, path: &Path, credit: bool) {
    let mut holder: HashMap<&str, &Lesson> = HashMap::new();
    for l in library {
        for id in &l.episodes {
            holder.entry(id.as_str()).or_insert(l);
        }
    }
    let deciding: HashSet<&str> = regrets.iter().filter_map(|e| e.regret.as_ref()).map(|r| r.decision_session.as_str()).collect();
    let mut by_session: HashMap<String, Vec<outcome::Outcome>> = HashMap::new();
    for o in outcomes.iter().filter(|o| deciding.contains(o.session.as_str())) {
        by_session.entry(o.session.clone()).or_default().push(o.clone());
    }
    for e in regrets {
        let Some(r) = &e.regret else { continue };
        let Some(holder) = holder.get(e.id.as_str()) else { continue };
        let target: Vec<String> = std::iter::once(holder.id.clone()).chain(holder.supersedes.iter().cloned()).collect();
        let records = by_session.entry(r.decision_session.clone()).or_default();
        let blamed = match credit {
            true => outcome::regretted(records, &r.decision_session, r.decision_ms, &e.id, &target, regret::strength(r), e.ms, &e.repo),
            false => Vec::new(),
        };
        let missed = match r.decision_ms > 0 && !r.decision_session.is_empty() {
            true => outcome::missed(records, &r.decision_session, r.decision_ms, Some(&holder.id), &holder.supersedes),
            false => Vec::new(),
        };
        let missed = missed.into_iter().map(|l| outcome::Outcome {
            kind: outcome::MISSED.into(),
            session: r.decision_session.clone(),
            lessons: vec![l],
            ms: r.decision_ms,
            repo: e.repo.clone(),
            cause: e.id.clone(),
            ..Default::default()
        });
        for o in blamed.into_iter().chain(missed.collect::<Vec<_>>()) {
            let _ = outcome::append(path, &o);
            records.push(o.clone());
            outcomes.push(o);
        }
    }
}

/// The state file of `session` in the store `home` ([`state_of`]), the one its hooks and its judge
/// ([`judge_in`]) write.
fn ctx_path(home: &Path, session: &str) -> PathBuf {
    crate::hook::state_file_in(&state_of(home), session)
}

/// Whether the session whose state file is `ctx` is still open at `now`: the file changed within
/// `outcome::IDLE_MS` (every prompt and touch appends to it). No file: not open.
fn open(ctx: &Path, now: i64) -> bool {
    quiet_at(ctx) > now
}

/// When the session whose state file is `ctx` is no longer [`open`]: `outcome::IDLE_MS` after the file
/// last changed; `i64::MIN` without one.
fn quiet_at(ctx: &Path) -> i64 {
    let ms = std::fs::metadata(ctx).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
    ms.map_or(i64::MIN, |ms| ms.saturating_add(outcome::IDLE_MS))
}

/// The sessions besides `session` whose waiting episodes (not in `done` nor `skipped`) a run with
/// `session` learns too: quiet ones, whose newest episode is `outcome::IDLE_MS` old at `now` and which
/// `is_open` (its state file, `open`) says are not open. A session left open never sends its end, and
/// the transcript sweep (sweep.rs `idle`) adds its last corrections after it went quiet. Each such
/// session costs one stat.
fn quiet(
    episodes: &[Episode],
    session: Option<&str>,
    done: &HashSet<String>,
    skipped: &HashSet<String>,
    now: i64,
    is_open: impl Fn(&str) -> bool,
) -> HashSet<String> {
    let Some(session) = session else { return HashSet::new() };
    let mut newest: HashMap<&str, i64> = HashMap::new();
    for e in episodes {
        let n = newest.entry(e.session.as_str()).or_insert(e.ms);
        *n = (*n).max(e.ms);
    }
    let waiting: HashSet<&str> =
        episodes.iter().filter(|e| e.session != session && !done.contains(&e.id) && !skipped.contains(&e.id)).map(|e| e.session.as_str()).collect();
    waiting.into_iter().filter(|s| newest[s] <= now - outcome::IDLE_MS && !is_open(s)).map(str::to_string).collect()
}

/// Episode kinds the removed hive made (a group's reflection, a rework), skipped where an older store has them.
const RETIRED: [&str; 2] = ["group", "rework"];

/// Where the episodes of a store route now, one lookup per repo (collective.rs `route_repo`).
struct Routes<'a> {
    cfg: Option<&'a crate::collective::Config>,
    home: PathBuf,
    base: PathBuf,
    by_repo: HashMap<String, Option<crate::collective::Route>>,
}

impl<'a> Routes<'a> {
    /// For the store `home` under `cfg`. Holds nothing without a config, nor in a store that is no
    /// collective's (the root store, a test's or an eval's directory).
    fn new(cfg: Option<&'a crate::collective::Config>, home: &Path) -> Self {
        let cfg = cfg.filter(|c| crate::collective::is_store(c, home));
        Routes { cfg, home: home.to_path_buf(), base: crate::collective::root_of(home), by_repo: HashMap::new() }
    }

    /// Where `e` belongs when that is not this store: its repo routes to another collective's store, or
    /// off, under the current config. `None`: it belongs here, or its route is unknown (never guessed),
    /// or the engineer placed it here by name ([`CORRECT`]).
    fn elsewhere(&mut self, e: &Episode) -> Option<crate::collective::Route> {
        let cfg = self.cfg?;
        if e.via == CORRECT {
            return None;
        }
        let (base, home) = (&self.base, &self.home);
        let r = self.by_repo.entry(e.repo.clone()).or_insert_with(|| crate::collective::route_repo(cfg, &e.repo, base)).clone()?;
        match &r {
            crate::collective::Route::Collective { home: h, .. } if h == home => None,
            _ => Some(r),
        }
    }
}

/// The waiting episodes of one repo that `borg learn` holds in a store because the repo routes elsewhere
/// now (`held`).
#[derive(Debug, Clone, PartialEq)]
pub struct HeldRepo {
    pub repo: String,
    /// Where the repo routes now: another collective (its name and store) or `Off`.
    pub route: crate::collective::Route,
    /// The held episodes' ids, in log order.
    pub episodes: Vec<String>,
}

/// The episodes of the store `home` that `borg learn` holds under `cfg`, per repo: not learned, not
/// skipped, not recorded here by name ([`CORRECT`]), of a repo that routes to another store (or off)
/// now. They wait, never learned here, until they are moved where they belong (`borg move <repo>`).
/// Reads this store and the config only.
pub fn held(home: &Path, cfg: Option<&crate::collective::Config>) -> Vec<HeldRepo> {
    let mut routes = Routes::new(cfg, home);
    if routes.cfg.is_none() {
        return Vec::new();
    }
    let done = learned_episodes(home);
    let skipped: HashSet<String> = std::fs::read_to_string(home.join("episodes-not-lessons.txt")).unwrap_or_default().lines().map(str::to_string).collect();
    let mut out: Vec<HeldRepo> = Vec::new();
    for e in read_jsonl::<Episode>(&home.join("episodes.jsonl")) {
        if done.contains(&e.id) || skipped.contains(&e.id) || RETIRED.contains(&e.kind.as_str()) {
            continue;
        }
        let Some(route) = routes.elsewhere(&e) else { continue };
        match out.iter_mut().find(|h| h.repo == e.repo) {
            Some(h) if !h.episodes.contains(&e.id) => h.episodes.push(e.id),
            Some(_) => {}
            None => out.push(HeldRepo { repo: e.repo, route, episodes: vec![e.id] }),
        }
    }
    out
}

/// Learn the store with the current outcome policy, printing progress after each model call.
pub fn learn_in_reporting(home: &Path, session: Option<&str>, ask: &dyn Fn(&str) -> Option<Value>) -> (usize, usize, usize) {
    LearnRun { home, session, track: learning(), now: now_ms() }.reporting(ask, &mut print_step)
}

struct LearnRun<'a> {
    home: &'a Path,
    session: Option<&'a str>,
    track: bool,
    now: i64,
}

impl LearnRun<'_> {
    fn reporting(self, ask: &dyn Fn(&str) -> Option<Value>, report: &mut dyn FnMut(Step)) -> (usize, usize, usize) {
        let cfg = crate::collective::load().ok().flatten();
        learn_in_config(self, cfg.as_ref(), ask, report)
    }
}

/// Episodes whose repos route to another store under `cfg` are held, never learned here ([`held`]).
///
/// One run per store at a time (an exclusive lock on `lessons.jsonl.lock`): session-end runs of several
/// drones share the veto episodes and the regret credits, and two runs reading the store before either
/// writes would learn a veto twice and count its credits twice. A waiting run then reads what the first
/// one wrote and has nothing left to do for them.
fn learn_in_config(
    run: LearnRun<'_>,
    cfg: Option<&crate::collective::Config>,
    ask: &dyn Fn(&str) -> Option<Value>,
    report: &mut dyn FnMut(Step),
) -> (usize, usize, usize) {
    if !crate::evolution::learning_allowed() {
        return (0, 0, 0);
    }
    // Candidates first (candidates.rs): the corrections among them become episodes this run learns.
    // No hook takes this lock: its writes wait for an erase as any command's do (live.rs `serialized`).
    crate::live::serialized(&run.home.join("lessons.jsonl"), || {
        if !crate::evolution::learning_allowed() {
            return (0, 0, 0);
        }
        let left = candidates::judge(run.home, run.session, ask, run.now, report);
        if !crate::evolution::learning_allowed() {
            return (0, 0, left);
        }
        let (new, merged, waiting) = learn_unlocked(run, cfg, ask, report);
        (new, merged, waiting + left)
    })
}

fn learn_unlocked(
    run: LearnRun<'_>,
    cfg: Option<&crate::collective::Config>,
    ask: &dyn Fn(&str) -> Option<Value>,
    report: &mut dyn FnMut(Step),
) -> (usize, usize, usize) {
    let lessons_path = run.home.join("lessons.jsonl");
    let outcomes = OutcomeLog::read(&lessons_path, run.track);
    let (library, done) = Library::read(run.home, &lessons_path);
    let skipped_path = run.home.join("episodes-not-lessons.txt");
    let EpisodeBatch { episodes, selection, regrets, state, vetoes, total } = EpisodeBatch::read(&run, cfg, done, &skipped_path);
    let mut store = LearningStore { run, lessons_path, skipped_path, library, outcomes, vetoes };
    let mut progress = Progress { total, ..Progress::default() };
    for e in episodes {
        if !store.consider(&e, &selection, &mut progress) {
            continue;
        }
        if let ControlFlow::Break(unpublished) = store.learn_episode(&e, ask, report, &mut progress) {
            let waiting = total.saturating_sub(progress.asked) + progress.failed + unpublished;
            return (progress.new, progress.merged, waiting);
        }
    }
    store.settle(&state, &regrets, &progress);
    (progress.new, progress.merged, progress.failed)
}

/// The episode snapshot, with route and session selection fixed for this run.
struct EpisodeBatch {
    episodes: Vec<Episode>,
    selection: EpisodeSelection,
    regrets: Vec<Episode>,
    state: PathBuf,
    vetoes: HashSet<String>,
    total: usize,
}

struct EpisodeSelection {
    done: HashSet<String>,
    skipped: HashSet<String>,
    quiet: HashSet<String>,
}

impl EpisodeSelection {
    fn finished(&self, e: &Episode) -> bool {
        self.done.contains(&e.id) || self.skipped.contains(&e.id)
    }

    fn includes(&self, e: &Episode, session: Option<&str>) -> bool {
        // A terminal veto may name an ended session; a quiet session may never send its end.
        session.is_none_or(|s| s == e.session) || e.kind == crate::veto::KIND || self.quiet.contains(&e.session)
    }
}

impl EpisodeBatch {
    fn read(run: &LearnRun<'_>, cfg: Option<&crate::collective::Config>, done: HashSet<String>, skipped_path: &Path) -> Self {
        let mut skipped: HashSet<String> = std::fs::read_to_string(skipped_path).unwrap_or_default().lines().map(str::to_string).collect();
        let episodes: Vec<Episode> =
            read_jsonl::<Episode>(&run.home.join("episodes.jsonl")).into_iter().filter(|e| !RETIRED.contains(&e.kind.as_str())).collect();
        // A repo that routes elsewhere waits, unlearned and unmarked, and keeps no session pending.
        // Treat it as skipped for this run only, never on disk.
        let mut routes = Routes::new(cfg, run.home);
        let held: HashSet<String> =
            episodes.iter().filter(|e| !done.contains(&e.id) && !skipped.contains(&e.id) && routes.elsewhere(e).is_some()).map(|e| e.id.clone()).collect();
        skipped.extend(held);
        let regrets = episodes.iter().filter(|e| e.kind == regret::KIND && e.regret.is_some()).cloned().collect();
        let state = state_of(run.home);
        let quiet = quiet(&episodes, run.session, &done, &skipped, run.now, |s| open(&ctx_path(run.home, s), run.now));
        let selection = EpisodeSelection { done, skipped, quiet };
        let vetoes = episodes.iter().filter(|e| e.kind == crate::veto::KIND).map(|e| e.id.clone()).collect();
        let total = episodes.iter().filter(|e| !selection.finished(e) && selection.includes(e, run.session)).count();
        Self { episodes, selection, regrets, state, vetoes, total }
    }
}

#[derive(Default)]
struct Progress {
    total: usize,
    asked: usize,
    new: usize,
    merged: usize,
    failed: usize,
    failures_in_row: usize,
    last_episode: HashMap<String, i64>,
    pending: HashSet<String>,
}

impl Progress {
    fn defer(&mut self, e: &Episode) {
        self.failed += 1;
        self.pending.insert(e.session.clone());
    }

    fn publication(&mut self, e: &Episode, result: Publication) -> ControlFlow<usize> {
        match result {
            Publication::New => self.new += 1,
            Publication::Merged => self.merged += 1,
            Publication::Erased => (),
            Publication::Deferred => self.defer(e),
            Publication::Disabled => return ControlFlow::Break(1),
        }
        ControlFlow::Continue(())
    }
}

/// Merge targets for this engineer: team and personal lessons, excluding moved or erased lessons.
struct Library {
    lessons: Vec<Lesson>,
    personal_ids: HashSet<String>,
    seen_erases: Option<Arc<crate::forget::Erased>>,
}

impl Library {
    fn read(home: &Path, lessons_path: &Path) -> (Self, HashSet<String>) {
        let team = lessons(lessons_path);
        let personal_lines = crate::reach::personal_all(home);
        // Episodes in tombstones and erased episodes are done too, though they have no merge target.
        let done = done_of(home, team.iter().chain(&personal_lines).flat_map(|l| l.episodes.iter().cloned()));
        let personal: Vec<Lesson> = personal_lines.into_iter().filter(|l| l.question != crate::reach::MOVED).collect();
        let personal_ids: HashSet<String> = personal.iter().map(|l| l.id.clone()).collect();
        let lessons = team.into_iter().filter(|l| l.reach != crate::reach::PERSONAL && !personal_ids.contains(&l.id)).chain(personal).collect();
        (Self { lessons, personal_ids, seen_erases: None }, done)
    }

    fn apply_erases(&mut self, home: &Path, e: &Episode) -> bool {
        // An erase after the run loaded its inputs must not let their text reach the model.
        // Its record names each episode it took, even if the run already read that episode.
        let erased = crate::forget::Erased::current(home);
        if !self.seen_erases.as_ref().is_some_and(|s| Arc::ptr_eq(s, &erased)) {
            self.lessons.retain(|l| !erased.lessons.contains(&l.id));
            self.seen_erases = Some(Arc::clone(&erased));
        }
        erased.episodes.contains(&e.id)
    }

    fn ask(&self, e: &Episode, ask: &dyn Fn(&str) -> Option<Value>) -> Option<EpisodeVerdict> {
        let listed = similar(e, &self.lessons);
        if !crate::evolution::learning_allowed() {
            return None;
        }
        let answer = generalise_among(e, &listed, ask);
        if !crate::evolution::learning_allowed() {
            return None;
        }
        // Keep the listed ids for the erase check under the write fence, not just the merge target.
        let listed = listed.into_iter().map(|l| l.id.clone()).collect();
        Some(EpisodeVerdict { answer, listed })
    }

    fn place(&self, l: &Lesson, e: &Episode) -> crate::reach::Placed {
        let team = self.lessons.iter().find(|x| x.id == l.id && !self.personal_ids.contains(&x.id));
        crate::reach::place(l, e, self.personal_ids.contains(&l.id), team)
    }

    fn note_placement(&mut self, placed: &crate::reach::Placed) {
        let written = placed.lesson().clone();
        if matches!(placed, crate::reach::Placed::Personal { .. }) {
            self.personal_ids.insert(written.id.clone());
        }
        self.lessons.retain(|x| x.id != written.id);
        self.lessons.push(written);
    }
}

struct EpisodeVerdict {
    answer: Result<Option<(Lesson, String)>, AskFailed>,
    listed: Vec<String>,
}

impl EpisodeVerdict {
    fn report(&self, progress: &Progress, started: Instant, report: &mut dyn FnMut(Step)) {
        let what = match &self.answer {
            Err(AskFailed) => "no answer from the model, left pending".to_string(),
            Ok(Some((l, _))) if l.version > 1 => format!("merged into {}: {}", l.id, l.question),
            Ok(Some((l, _))) => format!("new lesson {}: {}", l.id, l.question),
            Ok(None) => "not a lesson".to_string(),
        };
        report(Step { done: progress.asked, total: progress.total, verdict: &what, secs: started.elapsed().as_secs_f64() });
    }
}

/// A model verdict and its side effects are separate: an intervening erase may invalidate the answer.
struct LearningStore<'a> {
    run: LearnRun<'a>,
    lessons_path: PathBuf,
    skipped_path: PathBuf,
    library: Library,
    outcomes: OutcomeLog,
    vetoes: HashSet<String>,
}

#[derive(Clone, Copy)]
enum Publication {
    New,
    Merged,
    Erased,
    Deferred,
    Disabled,
}

impl LearningStore<'_> {
    fn consider(&mut self, e: &Episode, selection: &EpisodeSelection, progress: &mut Progress) -> bool {
        let last = progress.last_episode.entry(e.session.clone()).or_insert(e.ms);
        *last = (*last).max(e.ms);
        if selection.finished(e) || self.library.apply_erases(self.run.home, e) {
            return false;
        }
        if !selection.includes(e, self.run.session) {
            progress.pending.insert(e.session.clone());
            return false;
        }
        if progress.failures_in_row >= MAX_FAILURES {
            progress.defer(e);
            return false;
        }
        true
    }

    /// A break reports how many already-counted model calls still need to be counted as waiting.
    fn learn_episode(&mut self, e: &Episode, ask: &dyn Fn(&str) -> Option<Value>, report: &mut dyn FnMut(Step), progress: &mut Progress) -> ControlFlow<usize> {
        let started = Instant::now();
        let Some(verdict) = self.library.ask(e, ask) else { return ControlFlow::Break(0) };
        progress.asked += 1;
        verdict.report(progress, started, report);
        progress.failures_in_row = if verdict.answer.is_err() { progress.failures_in_row + 1 } else { 0 };
        match verdict.answer {
            Err(AskFailed) => progress.defer(e),
            Ok(Some((l, invariant))) => return progress.publication(e, self.publish(e, &l, &invariant, &verdict.listed)),
            Ok(None) => {
                let _ = append_line_unfenced(&self.skipped_path, &e.id);
                crate::stats::count(self.run.home, crate::stats::NOT_A_LESSON, &e.session, |ev| ev.engineer.clone_from(&e.engineer));
            }
        }
        ControlFlow::Continue(())
    }

    fn publish(&mut self, e: &Episode, l: &Lesson, invariant: &str, listed: &[String]) -> Publication {
        // Keep placement and its credits behind the same erase fence. An erase that took an input
        // lesson during the call leaves the episode pending: its next prompt no longer lists it.
        let Ok(_fence) = crate::fence::around(&self.lessons_path) else { return Publication::Deferred };
        if !crate::evolution::learning_allowed() {
            return Publication::Disabled;
        }
        let erased = crate::forget::Erased::current(self.run.home);
        if erased.episodes.contains(&e.id) {
            return Publication::Erased;
        }
        if erased.lessons.contains(&l.id) || listed.iter().any(|id| erased.lessons.contains(id)) {
            return Publication::Deferred;
        }
        let placed = self.library.place(l, e);
        let result = if placed.lesson().version > 1 { Publication::Merged } else { Publication::New };
        let source = episode_source(e);
        let _ = crate::reach::write(self.run.home, &placed);
        count_lesson(self.run.home, e, &placed, source);
        self.credit_veto(e, l, invariant, &placed);
        // A veto credited its own deliveries already; it never doubles as a correction or a miss.
        if self.run.track && e.kind != crate::veto::KIND {
            self.outcomes.record_correction(e, l);
        }
        self.library.note_placement(&placed);
        result
    }

    fn credit_veto(&self, e: &Episode, l: &Lesson, invariant: &str, placed: &crate::reach::Placed) {
        if e.kind != crate::veto::KIND {
            return;
        }
        // The same "no" said twice: merged into a lesson an earlier veto made.
        let earlier = self.library.lessons.iter().find(|x| x.id == l.id);
        if l.version > 1 && earlier.is_some_and(|o| o.episodes.iter().any(|id| id != &e.id && self.vetoes.contains(id))) {
            // Pair counts in the week the engineer said no, not when it was learned.
            crate::stats::count(self.run.home, crate::stats::VETO_REPEAT, &e.session, |ev| {
                ev.ms = if e.ms > 0 { e.ms } else { ev.ms };
                ev.engineer.clone_from(&e.engineer);
                ev.repo.clone_from(&e.repo);
                ev.lessons = vec![l.id.clone()];
                ev.text = crate::stats::excerpt(&e.correction, crate::stats::FEED_CHARS);
            });
        }
        if proposes(placed, invariant) {
            let _ = crate::veto::propose(self.run.home, l, invariant, e, self.run.now);
        }
    }
}

fn episode_source(e: &Episode) -> &'static str {
    match &e.regret {
        Some(r) if regret::is_review(r) => "review",
        Some(_) => "regret",
        None if e.kind == crate::veto::KIND => "veto",
        None => "session",
    }
}

fn count_lesson(home: &Path, e: &Episode, placed: &crate::reach::Placed, source: &str) {
    let written = placed.lesson();
    let kind = if written.version > 1 { crate::stats::LESSON_MERGED } else { crate::stats::LESSON_NEW };
    let why = if matches!(placed, crate::reach::Placed::Personal { .. }) { "personal" } else { source };
    crate::stats::count(home, kind, &e.session, |ev| {
        ev.engineer.clone_from(&e.engineer);
        ev.repo.clone_from(&e.repo);
        ev.lessons = vec![written.id.clone()];
        ev.why = why.into();
    });
}

struct OutcomeLog {
    path: PathBuf,
    read_log: Option<LogMark>,
    rows: Vec<outcome::Outcome>,
}

impl OutcomeLog {
    fn read(lessons_path: &Path, track: bool) -> Self {
        let path = outcome::path_beside(lessons_path);
        // Before any records from this run: what the settle's mark covers.
        let read_log = LogMark::of(&path);
        let rows = if track { outcome::read(&path) } else { Vec::new() };
        Self { path, read_log, rows }
    }

    fn append(&mut self, row: outcome::Outcome) {
        let _ = outcome::append(&self.path, &row);
        self.rows.push(row);
    }

    fn credit_tests(&mut self, state: &Path, session: &str) {
        if !test_credit() {
            return;
        }
        let tests = std::fs::read_to_string(state.join(format!("{}.tests", crate::notes::safe(session)))).unwrap_or_default();
        for row in outcome::tested(&self.rows, session, &tests) {
            self.append(row);
        }
    }

    fn record_correction(&mut self, e: &Episode, l: &Lesson) {
        let target = (l.version > 1).then_some(l.id.as_str());
        let contradicted = outcome::contradicted(&self.rows, &e.session, e.ms, target, &l.supersedes);
        self.append_corrections(outcome::CORRECTED, contradicted, e);
        let missed = outcome::missed(&self.rows, &e.session, e.ms, target, &l.supersedes);
        self.append_corrections(outcome::MISSED, missed, e);
    }

    fn append_corrections(&mut self, kind: &str, ids: Vec<String>, e: &Episode) {
        for id in ids {
            self.append(outcome::Outcome {
                kind: kind.into(),
                session: e.session.clone(),
                lessons: vec![id],
                ms: e.ms,
                repo: e.repo.clone(),
                ..Default::default()
            });
        }
    }
}

enum Settlement {
    Settled,
    Held,
    Disabled,
}

impl LearningStore<'_> {
    fn settle(&mut self, state: &Path, regrets: &[Episode], progress: &Progress) {
        if !self.run.track || !crate::evolution::learning_allowed() {
            return;
        }
        let home = self.run.home;
        credit_regrets(regrets, &store_lessons(home), &mut self.outcomes.rows, &self.outcomes.path, regret_credit());
        let ended = self.ended_sessions(progress);
        let mut held = HashSet::new();
        for s in &ended {
            match self.settle_session(state, s) {
                Settlement::Held => {
                    held.insert(s.as_str());
                }
                Settlement::Disabled => break,
                Settlement::Settled => (),
            }
        }
        if !crate::evolution::learning_allowed() {
            return;
        }
        self.mark_next_settle(progress, &held);
        // Folding the belief snapshot afresh catches edits inside the log that checkpoints miss.
        crate::facts::rebuild(&self.lessons_path);
    }

    fn ended_sessions(&self, progress: &Progress) -> Vec<String> {
        // The end hook ran, or the log is idle and the state file is quiet. A session working
        // without asks or episodes for a day can still be open.
        let run = &self.run;
        let mut ended: Vec<String> = outcome::idle_sessions(&self.outcomes.rows, &progress.last_episode, run.now)
            .into_iter()
            .filter(|s| !progress.pending.contains(*s) && !open(&ctx_path(run.home, s), run.now))
            .map(str::to_string)
            .collect();
        if let Some(s) = run.session.filter(|s| !ended.iter().any(|x| x == s) && !progress.pending.contains(*s)) {
            ended.push(s.to_string());
        }
        ended
    }

    fn settle_session(&mut self, state: &Path, s: &str) -> Settlement {
        if !crate::evolution::learning_allowed() {
            return Settlement::Disabled;
        }
        let run = &self.run;
        // No later stop will sweep job files that a detached check left behind.
        in_store(run.home, || crate::check_async::sweep(s));
        // A resumed session may be judging under its lock: never settle before its verdict.
        let ctx = || ctx_path(run.home, s);
        if crate::live::lock_state(&ctx(), now_ms(), crate::live::stale_ms(), crate::live::alive) == crate::live::Lock::Held {
            return Settlement::Held;
        }
        // An idle session whose end hook never ran gets its final verdict here, before crediting tests
        // and settling. The judge marks those verdicts so another end pass won't give them twice.
        let mut at = run.now;
        if Some(s) != run.session && judge_in(run.home, s) > 0 {
            self.outcomes.rows = outcome::read(&self.outcomes.path);
            at = at.max(now_ms());
        }
        if !crate::evolution::learning_allowed() {
            return Settlement::Disabled;
        }
        self.outcomes.credit_tests(state, s);
        // An ask left without a verdict is censored, never an ignore.
        let why = crate::hook::unjudged(&std::fs::read_to_string(ctx()).unwrap_or_default());
        for row in outcome::settle_with(&self.outcomes.rows, s, at, &|l| why.get(l).copied().unwrap_or(outcome::UNJUDGED_NO_CALL)) {
            self.outcomes.append(row);
        }
        Settlement::Settled
    }

    fn mark_next_settle(&self, progress: &Progress, held: &HashSet<&str>) {
        if let Some(log) = self.outcomes.read_log {
            // Idle by the log and quiet by its state file; retry held sessions at the next learn.
            let run = &self.run;
            let due = outcome::open_sessions(&self.outcomes.rows, &progress.last_episode)
                .into_iter()
                .map(|(s, idle_at)| if held.contains(s) { run.now } else { idle_at.max(quiet_at(&ctx_path(run.home, s))) })
                .min()
                .unwrap_or(i64::MAX);
            SettleMark { log, due }.write(run.home);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_build() {
        assert!(CORRECTION.is_some() && REJECTION.is_some() && DENIAL.is_some());
    }

    /// A regret or review finding checked against the erases before (notes/regret.rs `Held`, outside the
    /// fence) and erased before its append is neither appended nor counted, and its caller's event does
    /// not run; one not erased is, with its event.
    #[test]
    fn an_episode_erased_after_its_check_is_not_recorded() {
        let store = std::env::temp_dir().join(format!("borg-learn-unerased-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        std::fs::create_dir_all(&store).unwrap();
        let e = |id: &str| Episode {
            id: id.into(),
            session: "s-1".into(),
            ms: 5,
            correction: format!("fix subject of {id}"),
            kind: regret::KIND.into(),
            ..Episode::default()
        };
        let wanted: HashSet<String> = ["R1".to_string(), "R2".to_string()].into();
        let held = crate::notes::regret::Held::read(&store, &wanted);
        assert!(!held.contains("R1") && !held.contains("R2"), "checked before the erase");
        let record = r#"{"kind":"erase","ms":1,"by":"ann@x","lessons":[],"episodes":[{"id":"R1","session":"s-1","ms":5,"words":3,"from_call":true}]}"#;
        std::fs::write(store.join(crate::forget::FILE), format!("{record}\n")).unwrap();
        let mut events = 0;
        assert!(!record_unerased_in(&store, &e("R1"), || events += 1).unwrap(), "erased since the check");
        assert_eq!(events, 0, "its event is not written");
        assert!(!store.join("episodes.jsonl").exists());
        assert!(!store.join("stats").join("events.jsonl").exists(), "nothing counted");
        assert!(record_unerased_in(&store, &e("R2"), || events += 1).unwrap());
        assert_eq!(events, 1);
        let ids: Vec<String> = read_jsonl::<Episode>(&store.join("episodes.jsonl")).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["R2"]);
        let _ = std::fs::remove_dir_all(&store);
    }

    /// One git call gives the email and the name; the last value of a key wins, as git reads it.
    #[test]
    fn the_identity_is_the_git_email_and_name() {
        let text = "user.name Old Name\nuser.email ann@example.com\nuser.name Ann Example\n";
        assert_eq!(identity_of(text), ("ann@example.com".into(), "Ann Example".into()));
        assert_eq!(identity_of(""), (String::new(), String::new()));
        let dir = std::env::temp_dir().join(format!("borg-learn-identity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| assert!(Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap().status.success());
        git(&["init", "-q"]);
        git(&["config", "user.email", "ann@example.com"]);
        git(&["config", "user.name", "Ann Example"]);
        let d = dir.display().to_string();
        assert_eq!(identity(&d), ("ann@example.com".into(), "Ann Example".into()));
        assert_eq!(identity(&d).0, engineer(&d), "the same email as `engineer`");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_jsonl_appends_keep_every_line() {
        let dir = std::env::temp_dir().join(format!("borg-learn-append-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("episodes.jsonl");
        let (writers, each) = (8, 2000);
        std::thread::scope(|scope| {
            for w in 0..writers {
                let p = &p;
                scope.spawn(move || (0..each).for_each(|i| append_jsonl(p, &serde_json::json!({"w": w, "i": i})).unwrap()));
            }
        });
        assert_eq!(read_jsonl::<Value>(&p).len(), writers * each);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_regret_is_asked_with_its_own_prompt_and_the_shared_rules() {
        let r = regret::Regret {
            decision_task: "read the flag in b".into(),
            fix_subject: "fix: take the lock".into(),
            signals: vec!["subject".into()],
            age_days: 3,
            ..regret::Regret::default()
        };
        let e = Episode {
            kind: regret::KIND.into(),
            regret: Some(r),
            task: "make the flag safe".into(),
            ..ep("Rdddd-ffff", "Fixed later (3d, subject): fix: take the lock")
        };
        let shown = std::cell::RefCell::new(String::new());
        let l = generalise(&e, &[], &|p| {
            *shown.borrow_mut() = p.to_string();
            Some(json!({"is_lesson": true, "question": "Before reading a shared flag without a lock, has a concurrent writer been considered?",
                "situations": ["reading a shared flag across threads"], "consequence": "a race", "same_as": "", "area": "concurrency", "supersedes": []}))
        })
        .unwrap()
        .unwrap();
        let p = shown.into_inner();
        assert!(p.starts_with("A coding agent made a decision in an earlier session") && p.contains("3 days later"), "{p}");
        for part in [
            regret::neutral(REACH_RULES).as_str(),
            regret::FIELDS,
            AREA,
            regret::neutral(MERGE_RULES).as_str(),
            "## The decision (task)\nread the flag in b",
            "## The fix (subject, task)\nfix: take the lock\nmake the flag safe",
        ] {
            assert!(p.contains(part), "{part}");
        }
        assert!(!p.contains("## Engineer's correction") && !p.contains(OPENING) && !p.contains("correction"), "{p}");
        assert_eq!((l.id.as_str(), l.area.as_str(), l.episodes.as_slice()), ("LRdddd-ffff", "concurrency", &["Rdddd-ffff".to_string()][..]));
        // A correction keeps its prompt; a kind without its regret is asked as a correction.
        assert!(episode_prompt(&ep("e1", "no, the lock"), &[]).starts_with(OPENING));
        assert!(episode_prompt(&Episode { kind: regret::KIND.into(), ..ep("e2", "no") }, &[]).starts_with(OPENING));
    }

    /// The injected model for vetoes: like `fake_ask` on the veto's section, plus `invariant:<rest>`.
    fn fake_veto_ask(p: &str) -> Option<Value> {
        let reason = p.split("## Engineer's veto\n").nth(1)?.lines().next()?;
        let after = |k: &str| reason.split(k).nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string();
        let invariant = reason.split("invariant:").nth(1).unwrap_or("").trim().to_string();
        Some(json!({"is_lesson": true, "question": format!("Q {reason}"), "situations": [], "consequence": "c",
            "same_as": after("merge:"), "supersedes": [], "invariant": invariant}))
    }

    fn veto(id: &str, session: &str, ms: i64, reason: &str) -> Episode {
        Episode { kind: crate::veto::KIND.into(), ..at(id, session, ms, "ann@x", reason) }
    }

    #[test]
    fn a_veto_is_asked_with_its_own_prompt_and_schema() {
        let p = episode_prompt(&veto("no-s-1", "s", 1, "never read the commit log for merges"), &[]);
        assert!(p.starts_with(crate::veto::OPENING), "{p}");
        for part in [
            "## Engineer's veto\nnever read the commit log for merges",
            crate::veto::INVARIANT,
            REACH_RULES,
            FIELDS,
            MERGE_RULES,
            "## Task the agent had\nplan the relay",
        ] {
            assert!(p.contains(part), "{part}");
        }
        assert!(!p.contains(OPENING) && !p.contains("## Engineer's correction"));
        let without = episode_prompt(&Episode { agent: String::new(), ..veto("no-s-2", "s", 1, "no") }, &[]);
        assert!(without.contains("## What the agent proposed (excerpt)\n(not available)"), "{without}");
        assert!(schema_for(&p)["required"].as_array().unwrap().contains(&json!("invariant")));
        assert!(schema_for(&p)["properties"]["invariant"].is_object());
        let correction = episode_prompt(&ep("e1", "no, the lock"), &[]);
        assert_eq!(schema_for(&correction), schema(), "a correction's call is unchanged");
        // The invariant comes back with the lesson; a correction's answer has none.
        let (l, inv) =
            generalise_with(&veto("no-s-3", "s", 1, "merge lookups invariant: lookups go through the review API"), &[], &fake_veto_ask).unwrap().unwrap();
        assert_eq!((l.id.as_str(), inv.as_str()), ("Lno-s-3", "lookups go through the review API"));
        let (_, none) = generalise_with(&ep("e2", "no, the lock merge:x"), &[], &fake_ask).unwrap().unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn a_veto_is_learned_at_any_sessions_end_and_never_counted_as_a_correction() {
        let home = temp_home("veto-any");
        crate::learn::record_episode_in(&home, &veto("no-s1-1", "s1", 1, "never read the commit log for merges")).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &at("e1", "s1", 2, "ann@x", "a correction of s1")).unwrap();
        assert!(!crate::stats::events(&home).iter().any(|e| e.kind == crate::stats::CORRECTION), "count_correction skips a veto");
        // s2 ends: the veto of s1 is learned, s1's correction waits for its own session.
        assert_eq!(learn_in(&home, Some("s2"), &fake_veto_ask, true, 3), (1, 0, 0));
        let ls = lessons(&home.join("lessons.jsonl"));
        assert_eq!(ls.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["Lno-s1-1"]);
        let news: Vec<crate::stats::Event> = crate::stats::events(&home).into_iter().filter(|e| e.kind == crate::stats::LESSON_NEW).collect();
        assert_eq!(news[0].why, "veto");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_veto_merged_into_an_earlier_vetos_lesson_is_a_repeat() {
        let home = temp_home("veto-repeat");
        let repeats = |home: &Path| crate::stats::events(home).iter().filter(|e| e.kind == crate::stats::VETO_REPEAT).count();
        // A lesson from a correction, then a veto merged into it: no repeat (the first "no").
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "use the lock on the flag")).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &veto("no-s1-2", "s1", 2, "the lock again merge:Le0")).unwrap();
        // Le0 was asked in s1 before the veto: the veto credits it (veto.rs), learning never adds a correction.
        let asked = outcome::Outcome { kind: outcome::ASKED.into(), session: "s1".into(), lessons: vec!["Le0".into()], ms: 1, ..Default::default() };
        outcome::append(&home.join("outcomes.jsonl"), &asked).unwrap();
        learn_in(&home, None, &|p| if p.starts_with(crate::veto::OPENING) { fake_veto_ask(p) } else { fake_ask(p) }, true, 3);
        assert_eq!(repeats(&home), 0);
        let results = outcome::read(&home.join("outcomes.jsonl"));
        assert!(!results.iter().any(|o| o.kind == outcome::CORRECTED || o.kind == outcome::MISSED), "{results:?}");
        assert!(!crate::stats::events(&home).iter().any(|e| e.kind == crate::stats::CORRECTED));
        // A second veto with the same reason: merged into the lesson a veto is part of.
        append_jsonl(&home.join("episodes.jsonl"), &veto("no-s2-4", "s2", 4, "the lock, third time merge:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s2"), &fake_veto_ask, true, 5), (0, 1, 0));
        assert_eq!(repeats(&home), 1);
        let r = crate::stats::events(&home).into_iter().find(|e| e.kind == crate::stats::VETO_REPEAT).unwrap();
        assert_eq!((r.session.as_str(), r.lessons.clone()), ("s2", vec!["Le0".to_string()]));
        assert_eq!(r.ms, 4, "dated when the veto was said, the week of its own veto");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn an_invariant_of_a_veto_becomes_a_proposed_constraint_never_a_constraint() {
        let home = temp_home("veto-invariant");
        append_jsonl(&home.join("episodes.jsonl"), &veto("no-s1-1", "s1", 1, "no commit log invariant: merge lookups use the review API")).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &veto("no-s1-2", "s1", 2, "not now, later")).unwrap();
        learn_in(&home, Some("s1"), &fake_veto_ask, true, 3);
        let queue = crate::queen::entries(&home);
        assert_eq!(queue.len(), 1, "only the veto that named an invariant");
        assert_eq!((queue[0].kind, queue[0].session.as_str()), (crate::queen::Kind::Constraint, "s1"));
        assert!(
            queue[0].evidence.contains(&"invariant: merge lookups use the review API".to_string())
                && queue[0].evidence.contains(&"lesson Lno-s1-1".to_string())
        );
        assert!(!crate::veto::constraints_path(&home).exists());
        // A personal lesson never proposes; nor does one without an invariant.
        let l = Lesson { id: "L".into(), ..Lesson::default() };
        let personal = crate::reach::Placed::Personal { lesson: Box::new(l.clone()), withdraw: None };
        assert!(proposes(&crate::reach::Placed::Here(Box::new(l)), "x") && !proposes(&personal, "x"));
        assert!(!proposes(&crate::reach::Placed::Here(Box::default()), " "));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn detects_corrections_and_rejections() {
        assert!(is_correction("double check against spec document"));
        assert!(is_correction("No, let's not move this into the net"));
        assert!(!is_correction("let's pick up the gpt live plan"));
        let err = "The user doesn't want to proceed with this tool use. The tool use was rejected. the user said:\ncarefully check TOCTOU\nNote: The user's next message may contain a correction";
        assert_eq!(rejection(err).as_deref(), Some("carefully check TOCTOU"));
        assert_eq!(rejection("Exit code 1\nTraceback"), None);
        // omp's refusals carry no words; the reason follows as the next prompt.
        assert!(denied("Tool call denied by user: bash"));
        assert!(denied("Tool call rejected by user (edit)"));
        assert!(denied(
            "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed."
        ));
        assert!(!denied(err), "a rejection with words is captured directly");
        assert!(!denied("Exit code 1\nTool call denied by user: bash"), "only the harness's own message, not tool output");
    }

    #[test]
    fn known_holds_an_id_the_same_words_or_a_prompt_moments_apart() {
        let at = |id: &str, ms: i64, tool: Option<&str>, said: &str| Episode {
            id: id.into(),
            ms,
            session: "s1".into(),
            rejected_tool: tool.map(String::from),
            correction: said.into(),
            ..Episode::default()
        };
        let mut k = Known::default();
        // What the hook recorded: a rejection at capture time, a prompt.
        k.add(&at("s1-100000", 100_000, Some("Edit {}"), "use backoff,\n  not a fixed sleep"));
        k.add(&at("s1-200000", 200_000, None, "no, the other crate"));
        assert!(k.holds(&at("s1-Ttoolu_1", 70_000, Some("Edit {}"), "use backoff, not a fixed sleep")), "same words, whitespace aside");
        assert!(k.holds(&at("s1-100000", 1, None, "anything")), "same id");
        assert!(k.holds(&at("s1-201500", 201_500, None, "no, the other crate!")), "a prompt within SAME_MS");
        assert!(!k.holds(&at("s1-Ttoolu_2", 201_000, Some("Bash {}"), "keep the cache")), "a tool call's episode needs its id or its words");
        assert!(!k.holds(&Episode { via: ANSWER.into(), ..at("s1-Ttoolu_3", 200_500, None, "Exponential") }), "nor does an answer");
        assert!(!k.holds(&Episode { session: "s2".into(), ..at("s2-Tx", 100_000, Some("Edit {}"), "use backoff, not a fixed sleep") }));
        // Two calls the transcript named are two events, though their words match: a second rejection
        // with the same words, the same pick to another question.
        let mut t = Known::default();
        t.add(&at("s1-Ttoolu_4", 300_000, Some("Edit {}"), "keep it in the relay crate"));
        t.add(&Episode { via: ANSWER.into(), ..at("s1-Ttoolu_5", 400_000, None, "Create, no parent") });
        assert!(!t.holds(&at("s1-Ttoolu_6", 900_000, Some("Edit {}"), "keep it in the relay crate")), "another rejected call");
        assert!(!t.holds(&Episode { via: ANSWER.into(), ..at("s1-Ttoolu_7", 900_000, None, "Create, no parent") }), "another question");
        // An answer is never matched to a hook's episode by words.
        assert!(!k.holds(&Episode { via: ANSWER.into(), ..at("s1-Ttoolu_8", 900_000, None, "no, the other crate") }));
        assert_eq!(transcript_id("abcdefghij", "toolu_9", 5), "abcdefgh-Ttoolu_9");
        assert_eq!(transcript_id("abcdefghij", "", 5), "abcdefgh-5");

        // record_new_in appends once, and once within one batch.
        let store = std::env::temp_dir().join(format!("borg-known-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        let e = at("s1-Tq", 5, None, "Exponential");
        let mut readied = 0;
        assert_eq!(record_new_in(&store, vec![e.clone(), e.clone()], |_| readied += 1).unwrap().len(), 1);
        assert!(record_new_in(&store, vec![e.clone()], |_| panic!("a held episode is not readied")).unwrap().is_empty());
        assert_eq!(readied, 1);
        assert!(Known::read(&store).holds(&e));
        assert_eq!(read_jsonl::<Episode>(&store.join("episodes.jsonl")).len(), 1);
        let _ = std::fs::remove_dir_all(&store);
    }

    #[test]
    fn writers_at_once_append_an_episode_once() {
        let store = std::env::temp_dir().join(format!("borg-known-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        let e = Episode { id: "s1-Tx".into(), session: "s1".into(), correction: "keep the cache dir".into(), ..Episode::default() };
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    start.wait();
                    record_new_in(&store, vec![e.clone()], |_| std::thread::yield_now()).unwrap();
                });
            }
        });
        assert_eq!(read_jsonl::<Episode>(&store.join("episodes.jsonl")).len(), 1);
        let _ = std::fs::remove_dir_all(&store);
    }

    #[test]
    fn an_answer_is_asked_as_an_answer_and_counted_as_one() {
        let answer = Episode { via: ANSWER.into(), agent: "Which backoff?\n  options: Exponential | Linear".into(), ..ep("a1", "Exponential") };
        let p = episode_prompt(&answer, &[]);
        assert!(p.contains(ANSWERED) && p.contains("## Engineer's correction\nExponential"), "{p}");
        assert!(!episode_prompt(&ep("e1", "no"), &[]).contains(ANSWERED));
        let store = std::env::temp_dir().join(format!("borg-answer-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        count_correction(&store, &answer);
        let ev = crate::stats::live(&store);
        assert_eq!((ev.len(), ev[0].why.as_str()), (1, ANSWER));
        let _ = std::fs::remove_dir_all(&store);
    }

    fn ep(id: &str, correction: &str) -> Episode {
        Episode {
            id: id.into(),
            ms: 1,
            repo: "r".into(),
            session: "s".into(),
            task: "plan the relay".into(),
            agent: "one ReentrantLock guards delivery".into(),
            rejected_tool: None,
            correction: correction.into(),
            ..Episode::default()
        }
    }

    /// The injected model: `same_as` is the lesson id after "merge:" in the correction, if any, and
    /// `supersedes` the one after "supersede:".
    fn fake_ask(p: &str) -> Option<Value> {
        let correction = p.split("## Engineer's correction\n").nth(1)?.lines().next()?;
        let after = |k: &str| correction.split(k).nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string();
        let supersedes: Vec<String> = Some(after("supersede:")).filter(|x| !x.is_empty()).into_iter().collect();
        Some(json!({"is_lesson": true, "question": format!("Q {correction}"), "situations": [], "consequence": "c",
            "same_as": after("merge:"), "supersedes": supersedes}))
    }

    fn results(home: &Path) -> Vec<(String, String, String)> {
        outcome::read(&home.join("outcomes.jsonl")).into_iter().filter(|o| o.kind != outcome::ASKED).map(|o| (o.kind, o.session, o.lessons.join(","))).collect()
    }

    #[test]
    fn every_model_call_is_reported_with_its_place_and_verdict() {
        let home = temp_home("progress");
        for e in [at("e0", "s0", 1, "ann@x", "use the lock on the flag"), at("e1", "s0", 2, "bob@x", "the lock again merge:Le0")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        let mut steps = Vec::new();
        let run = |now| LearnRun { home: &home, session: None, track: false, now };
        run(3).reporting(&fake_ask, &mut |st| steps.push((st.done, st.total, st.verdict.split(':').next().unwrap().to_string())));
        assert_eq!(steps, [(1, 2, "new lesson Le0".to_string()), (2, 2, "merged into Le0".to_string())]);
        // A second run has nothing left to ask, so it reports nothing.
        steps.clear();
        run(4).reporting(&fake_ask, &mut |st| steps.push((st.done, st.total, String::new())));
        assert!(steps.is_empty());
        let _ = std::fs::remove_dir_all(home);
    }

    /// An erase that runs while the model generalises an episode (`borg memory forget` of that episode,
    /// or of the lesson it merges into) is seen when the answer is written, under the store's write
    /// fence: no lesson of the erased episode is written, and the other episodes are learned.
    #[test]
    fn an_episode_erased_during_the_model_call_is_never_learned() {
        let home = temp_home("erased-midway");
        let secret = "the vault code is 4471";
        for e in [at("e0", "s0", 1, "ann@x", secret), at("e1", "s0", 2, "bob@x", "use the lock on the flag")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        let h = home.clone();
        let ask = move |p: &str| {
            if p.contains(secret) {
                crate::forget::apply(&h, &["e0"], "ann@x", 5).unwrap();
            }
            fake_ask(p)
        };
        let (new, _, _) = learn_in(&home, None, &ask, false, 3);
        assert_eq!(new, 1, "only the other episode becomes a lesson");
        let lessons = std::fs::read_to_string(home.join("lessons.jsonl")).unwrap();
        assert!(!lessons.contains("4471") && lessons.contains("use the lock"), "{lessons}");
        let _ = std::fs::remove_dir_all(home);
    }

    /// A lesson erased while a `borg learn` run goes (here during its first model call) is not listed
    /// among the similar lessons of a later episode's prompt, and no lesson written holds its text.
    #[test]
    fn a_lesson_erased_during_a_run_is_not_shown_to_the_model_again() {
        let home = temp_home("erased-listed");
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "use the lock on the flag")).unwrap();
        learn_in(&home, Some("s0"), &fake_ask, false, 2);
        let question = "Q use the lock on the flag";
        assert!(std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(question));
        for e in [at("e1", "s1", 10, "bob@x", "the lock on the flag once more"), at("e2", "s1", 11, "cy@x", "the lock on the flag again")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        let prompts = std::cell::RefCell::new(Vec::<String>::new());
        let h = home.clone();
        let ask = |p: &str| {
            if prompts.borrow().is_empty() {
                crate::forget::apply(&h, &["Le0"], "ann@x", 12).unwrap();
            }
            prompts.borrow_mut().push(p.to_owned());
            fake_ask(p)
        };
        learn_in(&home, Some("s1"), &ask, false, 13);
        let prompts = prompts.into_inner();
        assert_eq!(prompts.len(), 2, "both episodes asked");
        assert!(prompts[0].contains(question), "listed before the erase: {}", prompts[0]);
        assert!(!prompts[1].contains(question), "listed after the erase: {}", prompts[1]);
        let lessons = std::fs::read_to_string(home.join("lessons.jsonl")).unwrap();
        assert!(!lessons.contains(question), "{lessons}");
        let _ = std::fs::remove_dir_all(home);
    }

    /// An answer that supersedes a lesson the prompt listed, erased while the model ran, is not
    /// written: it would keep the erased id, and maybe its text. The episode waits for a later run,
    /// whose prompt no longer lists that lesson.
    #[test]
    fn an_answer_superseding_a_lesson_erased_during_the_call_is_not_written() {
        let home = temp_home("erased-superseded");
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "use the lock on the flag")).unwrap();
        learn_in(&home, Some("s0"), &fake_ask, false, 2);
        append_jsonl(&home.join("episodes.jsonl"), &at("e1", "s1", 10, "bob@x", "no, CAS on the flag supersede:Le0")).unwrap();
        let prompts = std::cell::RefCell::new(Vec::<String>::new());
        let h = home.clone();
        let ask = |p: &str| {
            if prompts.borrow().is_empty() {
                crate::forget::apply(&h, &["Le0"], "ann@x", 12).unwrap();
            }
            prompts.borrow_mut().push(p.to_owned());
            fake_ask(p)
        };
        assert_eq!(learn_in(&home, Some("s1"), &ask, false, 13), (0, 0, 1), "left waiting");
        assert!(prompts.borrow()[0].contains("[Le0]"), "listed before the erase: {}", prompts.borrow()[0]);
        assert!(lessons(&home.join("lessons.jsonl")).is_empty());
        // The next run learns the episode, against a library without the erased lesson.
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, false, 14).0, 1);
        let written = lessons(&home.join("lessons.jsonl"));
        assert_eq!(written.len(), 1);
        assert!(written[0].supersedes.is_empty() && written[0].question.contains("CAS on the flag"), "{written:?}");
        let _ = std::fs::remove_dir_all(home);
    }

    /// An answer kept out because a lesson its prompt listed was erased during the call leaves its
    /// session pending: not settled before the episode is learned, so the delivery asked in it gets one
    /// result, the correction the next run finds.
    #[test]
    fn a_session_whose_answer_an_erase_kept_out_is_not_settled_before_its_episode_is_learned() {
        let home = temp_home("erased-unsettled");
        for e in [at("e0", "s0", 1, "ann@x", "use the lock on the flag"), at("e1", "s0", 2, "ann@x", "retry the flag write with jitter")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        learn_in(&home, Some("s0"), &fake_ask, true, 3);
        asked(&home, "s1", 10, &["Le1"]);
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s1", 20, "bob@x", "no, CAS on the flag supersede:Le1")).unwrap();
        let prompts = std::cell::RefCell::new(Vec::<String>::new());
        let h = home.clone();
        let ask = |p: &str| {
            if prompts.borrow().is_empty() {
                crate::forget::apply(&h, &["Le0"], "ann@x", 21).unwrap();
            }
            prompts.borrow_mut().push(p.to_owned());
            fake_ask(p)
        };
        assert_eq!(learn_in(&home, Some("s1"), &ask, true, 30), (0, 0, 1), "left waiting");
        assert!(prompts.borrow()[0].contains("[Le0]"), "listed before the erase: {}", prompts.borrow()[0]);
        assert!(!results(&home).iter().any(|(_, s, _)| s == "s1"), "s1 not settled: {:?}", results(&home));
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, true, 40), (1, 0, 0));
        let s1: Vec<_> = results(&home).into_iter().filter(|(_, s, _)| s == "s1").collect();
        assert_eq!(s1, [(outcome::CORRECTED.into(), "s1".into(), "Le1".into())]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_lesson_contradicted_after_asking_is_corrected_not_followed() {
        let home = temp_home("contradicted");
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "use the lock on the flag")).unwrap();
        learn_in(&home, Some("s0"), &fake_ask, true, 2);
        // s1 asks Le0, then the engineer contradicts it: a new lesson superseding Le0.
        asked(&home, "s1", 10, &["Le0"]);
        append_jsonl(&home.join("episodes.jsonl"), &at("e1", "s1", 20, "bob@x", "no, CAS on the flag supersede:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, true, 30), (1, 0, 0));
        assert_eq!(results(&home), [(outcome::CORRECTED.into(), "s1".into(), "Le0".into())]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_correction_of_a_lesson_that_applied_but_was_not_asked_is_a_miss() {
        let home = temp_home("missed");
        for e in [at("e0", "s0", 1, "ann@x", "use the lock on the flag"), at("e1", "s0", 2, "bob@x", "retry with jitter")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        learn_in(&home, Some("s0"), &fake_ask, true, 3);
        // s1's check graded both as applying and chose to ask only Le1; the engineer then corrects the
        // drone on Le0's concern: Le0 was needed and not asked.
        let graded = outcome::Outcome {
            kind: outcome::GRADED.into(),
            session: "s1".into(),
            lessons: vec!["Le0".into(), "Le1".into()],
            ms: 10,
            repo: "r".into(),
            grades: vec![2, 3],
            ranks: vec![0, 1],
            applied: 2,
            chosen: vec!["Le1".into()],
            ..Default::default()
        };
        outcome::append(&home.join("outcomes.jsonl"), &graded).unwrap();
        asked(&home, "s1", 11, &["Le1"]);
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s1", 20, "cy@x", "no, the lock on the flag merge:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, true, 30), (0, 1, 0));
        let r = results(&home);
        assert!(r.contains(&(outcome::MISSED.into(), "s1".into(), "Le0".into())), "{r:?}");
        // The asked one is not a miss; a second run records nothing new.
        assert!(!r.iter().any(|(k, _, l)| k == outcome::MISSED && l == "Le1"), "{r:?}");
        learn_in(&home, Some("s1"), &fake_ask, true, 40);
        assert_eq!(results(&home).iter().filter(|(k, ..)| k == outcome::MISSED).count(), 1);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn siding_with_one_side_of_a_disagreement_corrects_the_other() {
        let home = temp_home("sides");
        for e in [at("e0", "s0", 1, "ann@x", "use the lock on the flag"), at("e1", "s0", 2, "bob@x", "use CAS on the flag")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        learn_in(&home, Some("s0"), &fake_ask, true, 3);
        // The conscience rendered Le0 and Le1 as one disagreement; the engineer sides with Le0.
        let o = outcome::Outcome {
            kind: outcome::ASKED.into(),
            session: "s1".into(),
            lessons: vec!["Le0".into(), "Le1".into()],
            ms: 10,
            repo: "r".into(),
            groups: vec![vec!["Le0".into(), "Le1".into()]],
            ..Default::default()
        };
        outcome::append(&home.join("outcomes.jsonl"), &o).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s1", 20, "cy@x", "no, the lock on the flag merge:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, true, 30), (0, 1, 0));
        assert_eq!(results(&home), [(outcome::CORRECTED.into(), "s1".into(), "Le1".into()), (outcome::NOT_CORRECTED.into(), "s1".into(), "Le0".into())]);
        // cy joined Le0 at the correction; ann's earlier evidence is not his.
        let l0 = lessons(&home.join("lessons.jsonl")).into_iter().find(|l| l.id == "Le0").unwrap();
        assert_eq!(l0.joined.get("cy@x"), Some(&20));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn the_learn_prompt_offers_at_most_merge_candidates_lessons_for_merging() {
        let lib: Vec<Lesson> = (0..MERGE_CANDIDATES + 2)
            .map(|i| Lesson {
                id: format!("L{i}"),
                origin_ms: i as i64,
                question: format!("Is the ReentrantLock held while delivery {i} runs?"),
                consequence: "c".into(),
                version: 1,
                ..Lesson::default()
            })
            .collect();
        let e = ep("e1", "no, the ReentrantLock must guard delivery");
        let offered = similar(&e, &lib);
        assert_eq!(offered.len(), MERGE_CANDIDATES, "every lesson matches; the prompt offers the best few");
        let prompt = std::cell::RefCell::new(String::new());
        let _ = generalise(&e, &lib, &|p| {
            *prompt.borrow_mut() = p.to_string();
            None
        });
        let named = lib.iter().filter(|l| prompt.borrow().contains(&format!("[{}]", l.id))).count();
        assert_eq!(named, MERGE_CANDIDATES, "{}", prompt.borrow());
    }

    #[test]
    fn a_superseded_lesson_is_not_a_merge_target_its_successor_is_shown() {
        let lesson = |id: &str, ms: i64, q: &str, sup: &[&str]| Lesson {
            id: id.into(),
            origin_ms: ms,
            repo: "r".into(),
            question: q.into(),
            situations: vec![],
            consequence: "c".into(),
            support: 1,
            episodes: vec![],
            history: vec![],
            version: 1,
            engineers: vec!["ann@x".into()],
            joined: Default::default(),
            area: "concurrency".into(),
            supersedes: sup.iter().map(|s| s.to_string()).collect(),
            source: String::new(),
            scope: vec![],
            overrides: String::new(),
            origin: String::new(),
            facets: vec![],
            reach: String::new(),
        };
        let lib = [lesson("L0", 1, "Is the closed flag guarded by the ReentrantLock?", &[]), lesson("L1", 2, "Would a CAS suffice?", &["L0"])];
        // ann reverts to the lock: the model only sees L1 (in L0's place), contradicts it, and the
        // restored view becomes a new lesson that supersedes L1 and is asked again.
        let shown = std::cell::RefCell::new(String::new());
        let back = generalise(&ep("e9", "no, guard the closed flag with the ReentrantLock"), &lib, &|p| {
            *shown.borrow_mut() = p.to_string();
            Some(json!({"is_lesson": true, "question": "Is the closed flag guarded by the ReentrantLock?", "situations": [],
                "consequence": "c", "same_as": "L0", "area": "concurrency", "supersedes": ["L1"]}))
        })
        .unwrap()
        .unwrap();
        let shown = shown.into_inner();
        assert!(shown.contains("[L1]") && !shown.contains("[L0]"), "{shown}");
        assert_eq!((back.version, back.supersedes.clone()), (1, vec!["L1".to_string()]), "same_as on a hidden lesson is no merge");
        let all: Vec<Challenge> = lib
            .iter()
            .chain([&back])
            .map(|l| Challenge {
                id: l.id.clone(),
                origin_ms: l.origin_ms,
                question: l.question.clone(),
                engineers: l.engineers.clone(),
                supersedes: l.supersedes.clone(),
                ..Default::default()
            })
            .collect();
        assert_eq!(trust::successors(&all).get("L0").map(String::as_str), Some(back.id.as_str()));
    }

    /// `fake_ask`, judging a correction that says "mine only" personal.
    fn fake_personal(p: &str) -> Option<Value> {
        let mut v = fake_ask(p)?;
        if p.split("## Engineer's correction\n").nth(1)?.lines().next()?.contains("mine only") {
            v["reach"] = json!(crate::reach::PERSONAL);
        }
        Some(v)
    }

    #[test]
    fn a_personal_lesson_stays_in_its_collective_is_learned_once_and_delivered_only_there() {
        let base = temp_home("personal");
        let (work, oss) = (crate::collective::store(&base, "work"), crate::collective::store(&base, "oss"));
        std::fs::create_dir_all(&oss).unwrap();
        append_jsonl(&work.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "no co-author trailer, mine only")).unwrap();
        let calls = std::cell::Cell::new(0);
        let ask = |p: &str| {
            calls.set(calls.get() + 1);
            fake_personal(p)
        };
        assert_eq!(learn_in(&work, None, &ask, false, 3), (1, 0, 0));
        let personal = crate::reach::personal_lessons(&work);
        assert_eq!(personal.iter().map(|l| (l.id.as_str(), l.reach.as_str())).collect::<Vec<_>>(), [("Le0", crate::reach::PERSONAL)]);
        assert!(lessons(&work.join("lessons.jsonl")).is_empty(), "nothing in the team's lessons");
        assert_eq!(std::fs::read_dir(base.join("collectives")).unwrap().count(), 2, "no other store written");
        assert!(!oss.join("lessons.jsonl").exists() && !crate::reach::personal_path(&oss).exists());
        // Learned once: the second run finds its episode done and asks nothing.
        assert_eq!(learn_in(&work, None, &ask, false, 4), (0, 0, 0));
        assert_eq!(calls.get(), 1);
        // A later correction merging into it stays personal, whatever its own verdict: a merge never widens.
        append_jsonl(&work.join("episodes.jsonl"), &at("e1", "s1", 5, "ann@x", "the trailer again merge:Le0")).unwrap();
        assert_eq!(learn_in(&work, None, &ask, false, 6), (0, 1, 0));
        assert_eq!(crate::reach::personal_lessons(&work)[0].version, 2);
        assert!(lessons(&work.join("lessons.jsonl")).is_empty());
        assert_eq!(learned_episodes(&work), ["e0".to_string(), "e1".to_string()].into_iter().collect());
        // Delivered in this collective's sessions, as a team lesson for this engineer; in another
        // collective's never, nor in the team's own view of the store.
        let aliases = crate::collective::Aliases::default();
        let here = crate::conscience::load_store_with(&work.join("lessons.jsonl"), None, &aliases);
        assert!(here.iter().any(|c| c.id == "Le0" && crate::reach::deliverable(c, &["r".into()])), "{here:?}");
        assert!(crate::conscience::load_store_with(&oss.join("lessons.jsonl"), None, &aliases).is_empty());
        assert!(crate::conscience::load_with(&work.join("lessons.jsonl"), None, &aliases).is_empty());
        // Asked beside a team lesson: the team's synced logs name the team lesson only, never the
        // personal one (its id, when, which repo).
        for id in ["Le0", "Lteam"] {
            let o =
                outcome::Outcome { kind: outcome::ASKED.into(), session: "s9".into(), lessons: vec![id.into()], ms: 9, repo: "r".into(), ..Default::default() };
            outcome::append(&work.join("outcomes.jsonl"), &o).unwrap();
        }
        crate::stats::count(&work, crate::stats::LESSON_NEW, "s9", |ev| ev.lessons = vec!["Lteam".into()]);
        assert!(outcome::publish(&work) > 0 && crate::stats::rollup(&work) > 0);
        for f in [outcome::TEAM_FILE, "stats.jsonl"] {
            let text = std::fs::read_to_string(work.join(f)).unwrap();
            assert!(text.contains("Lteam") && !text.contains("Le0"), "{f}: {text}");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_personal_lesson_replaces_its_tombstone_where_it_is_delivered() {
        let base = temp_home("tombstone");
        let work = crate::collective::store(&base, "work");
        let l = Lesson { id: "L1".into(), question: "short commit subjects?".into(), version: 2, engineers: vec!["ann@x".into()], ..Lesson::default() };
        append_jsonl(&work.join("lessons.jsonl"), &crate::reach::tombstone(&l)).unwrap();
        append_jsonl(&crate::reach::personal_path(&work), &Lesson { reach: crate::reach::PERSONAL.into(), ..l }).unwrap();
        let cs = crate::conscience::load_store_with(&work.join("lessons.jsonl"), None, &crate::collective::Aliases::default());
        assert_eq!(cs.len(), 1);
        assert!(cs[0].question == "short commit subjects?" && crate::reach::deliverable(&cs[0], &[]));
        assert_eq!(store_lessons(&work).len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_personal_lesson_moved_elsewhere_is_neither_delivered_nor_merged_into_here() {
        let base = temp_home("moved-personal");
        let work = crate::collective::store(&base, "work");
        let l = Lesson {
            id: "Le0".into(),
            question: "short commit subjects?".into(),
            version: 1,
            episodes: vec!["e0".into()],
            reach: crate::reach::PERSONAL.into(),
            engineers: vec!["ann@x".into()],
            ..Lesson::default()
        };
        append_jsonl(&crate::reach::personal_path(&work), &l).unwrap();
        // What `borg move` leaves behind (moves.rs): the tombstone keeps the episodes.
        let t = Lesson { version: 2, question: crate::reach::MOVED.into(), consequence: String::new(), ..l.clone() };
        append_jsonl(&crate::reach::personal_path(&work), &t).unwrap();
        append_jsonl(&work.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "short subjects, mine only")).unwrap();
        let cs = crate::conscience::load_store_with(&work.join("lessons.jsonl"), None, &crate::collective::Aliases::default());
        assert!(cs.is_empty(), "the tombstone is never delivered: {cs:?}");
        assert!(store_lessons(&work).is_empty() && crate::reach::personal_lessons(&work).is_empty());
        assert!(learned_episodes(&work).contains("e0"), "its episodes stay learned");
        // A later correction that would merge into it makes a lesson of its own: the moved one stays gone.
        append_jsonl(&work.join("episodes.jsonl"), &at("e1", "s1", 2, "ann@x", "subjects moved to another collective again merge:Le0 mine only")).unwrap();
        assert_eq!(learn_in(&work, None, &fake_personal, false, 3), (1, 0, 0), "e0 is done; e1 cannot merge into Le0");
        let latest = crate::learn::lessons(&crate::reach::personal_path(&work));
        assert_eq!(latest.iter().find(|l| l.id == "Le0").map(|l| l.question.as_str()), Some(crate::reach::MOVED));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_hooks_episode_waits_for_a_move_rewriting_the_log() {
        let home = temp_home("record-locked");
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let log = home.join("episodes.jsonl");
        let mover = {
            let log = log.clone();
            std::thread::spawn(move || {
                crate::live::locked(&log, || {
                    held_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    // A move's rewrite: the log taken whole while the lock is held.
                    std::fs::write(&log, "").unwrap();
                })
            })
        };
        held_rx.recv().unwrap();
        let writer = {
            let home = home.clone();
            std::thread::spawn(move || record_episode_locked(&home, &at("e1", "s1", 1, "ann@x", "no, use the lock")).unwrap())
        };
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert!(std::fs::read_to_string(&log).unwrap_or_default().is_empty(), "the append waits for the lock");
        go_tx.send(()).unwrap();
        mover.join().unwrap();
        writer.join().unwrap();
        assert!(std::fs::read_to_string(&log).unwrap().contains("\"e1\""), "and lands after the rewrite, not in it");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_repo_reach_without_a_repo_is_the_teams() {
        let reach = |repo: &str, same_as: &str, lib: &[Lesson]| {
            let e = Episode { repo: repo.into(), ..ep("e1", "in the library keep the upstream grammar") };
            let answer = json!({"is_lesson": true, "question": "Q", "situations": [], "consequence": "c", "same_as": same_as, "area": "", "supersedes": [], "reach": "repo"});
            generalise(&e, lib, &|_| Some(answer.clone())).unwrap().unwrap().reach
        };
        assert_eq!(reach("", "", &[]), "", "a borg correct without --repo: heard by the team, not nowhere");
        assert_eq!(reach("lib", "", &[]), crate::reach::REPO);
        let old = Lesson { id: "L0".into(), question: "Does the library keep the upstream grammar?".into(), version: 1, ..Lesson::default() };
        assert_eq!(reach("lib", "L0", std::slice::from_ref(&old)), "", "merged into a lesson of no repo");
    }

    #[test]
    fn an_episode_of_a_repo_that_routes_elsewhere_now_is_held_and_listed() {
        let base = temp_home("held");
        let repos = base.join("repos");
        for d in ["work/app", "oss/lib"] {
            std::fs::create_dir_all(repos.join(d)).unwrap();
        }
        let config = |oss: &str| -> crate::collective::Config {
            serde_json::from_value(json!({"collectives": [
                {"name": "work", "paths": [repos.join("work")]},
                {"name": "oss", "paths": [repos.join(oss)]}]}))
            .unwrap()
        };
        let cfg = config("oss/lib");
        let (work, oss) = (crate::collective::store(&base, "work"), crate::collective::store(&base, "oss"));
        let on = |id: &str, repo: &str, via: &str| Episode { repo: repo.into(), via: via.into(), ..at(id, "s0", 1, "ann@x", &format!("check {id}")) };
        for e in [on("e0", "app", ""), on("e1", "lib", ""), on("e2", "lib", CORRECT), on("e3", "elsewhere", ""), on("e4", "lib", "")] {
            append_jsonl(&work.join("episodes.jsonl"), &e).unwrap();
        }
        let calls = std::cell::Cell::new(0);
        let ask = |p: &str| {
            calls.set(calls.get() + 1);
            fake_ask(p)
        };
        // Learned here: its repo routes here, it was recorded here by name, or its route is unknown.
        let run = |now| LearnRun { home: &work, session: None, track: false, now };
        assert_eq!(learn_in_config(run(3), Some(&cfg), &ask, &mut |_| {}), (3, 0, 0));
        let mut learned: Vec<String> = lessons(&work.join("lessons.jsonl")).into_iter().map(|l| l.id).collect();
        learned.sort();
        assert_eq!(learned, ["Le0", "Le2", "Le3"]);
        let route = crate::collective::Route::Collective { name: "oss".into(), home: oss.clone(), share: crate::collective::Share::Team };
        assert_eq!(held(&work, Some(&cfg)), [HeldRepo { repo: "lib".into(), route, episodes: vec!["e1".into(), "e4".into()] }]);
        // Held, not skipped: nothing marks them, and a second run asks nothing.
        assert!(!work.join("episodes-not-lessons.txt").exists());
        assert_eq!(learn_in_config(run(4), Some(&cfg), &ask, &mut |_| {}), (0, 0, 0));
        assert_eq!(calls.get(), 3);
        // No config, or a store that is no collective's: nothing is held.
        assert!(held(&work, None).is_empty() && held(&base, Some(&cfg)).is_empty());
        // Routed here again: learned here.
        let back = config("oss/none");
        assert!(held(&work, Some(&back)).is_empty());
        assert_eq!(learn_in_config(run(5), Some(&back), &ask, &mut |_| {}), (2, 0, 0));
        let _ = std::fs::remove_dir_all(base);
    }

    /// `lessons` before its two passes: every line parsed whole, the latest version per id kept.
    fn lessons_whole(path: &Path) -> Vec<Lesson> {
        let mut by: HashMap<String, Lesson> = HashMap::new();
        for l in read_jsonl::<Lesson>(path) {
            if by.get(&l.id).is_none_or(|o| o.version <= l.version) {
                by.insert(l.id.clone(), l);
            }
        }
        let mut v: Vec<Lesson> = by.into_values().collect();
        v.sort_by_key(|l| l.origin_ms);
        v
    }

    /// The two passes keep exactly the lessons a whole parse of every line kept, on edge lines and the
    /// lessons of a real store (`BORG_BENCH_STORE`). Lessons of one origin came in the map's order
    /// before, so they are compared as a set; the new order is the order of their first lines.
    #[test]
    fn lessons_keep_what_the_whole_parse_kept() {
        let home = temp_home("lessons-oracle");
        let path = home.join("lessons.jsonl");
        let l = |id: &str, version: u32, q: &str| {
            json!({"id": id, "origin_ms": 1, "repo": "r", "question": q, "situations": [], "consequence": "c", "support": 1, "episodes": [], "history": [], "version": version})
                .to_string()
        };
        let edges = vec![
            l("L1", 1, "one"),
            l("L1", 2, "one, merged"),
            l("L1", 2, "one, merged again"),
            l("L1", 1, "one, late"),
            // Newest, but no `Lesson` (no question): the one before stands.
            r#"{"id":"L1","version":9}"#.into(),
            // An escaped id: L2's lines are one lesson.
            l("L2", 1, "two"),
            l("L2", 3, "two, escaped").replace(r#""id":"L2""#, &format!(r#""id":"{}""#, crate::jsonl::escaped("L2"))),
            // Duplicate keys, a version above u32, wrong types, an escape the whole parse refuses.
            l("L3", 1, "three"),
            l("L3", 4, "x").replacen('{', r#"{"version":5,"#, 1),
            l("L3", 4, "x").replacen('{', r#"{"id":"L3","#, 1),
            l("L3", 4, "x").replacen('{', r#"{"question":"q","#, 1),
            l("L3", 4, "x").replace(r#""version":4"#, r#""version":5000000000"#),
            l("L3", 4, "x").replace(r#""version":4"#, r#""version":-4"#),
            l("L3", 4, "x").replace(r#""id":"L3""#, r#""id":3"#),
            l("L3", 4, "x").replace(r#""question":"x""#, r#""question":"\ud800""#),
            l("L3", 4, "x").replacen('{', r#"{"z":"\ud800","#, 1),
            // Truncated, trailing characters, whitespace, empty, not an object.
            l("L4", 1, "four").trim_end_matches('}').to_string(),
            l("L4", 2, "four") + " x",
            l("L4", 3, "four") + " ",
            " ".into(),
            String::new(),
            "[]".into(),
            // Optional and list fields of the wrong type, or holding what `Value` or `String` refuses.
            l("L5", 1, "five"),
            l("L5", 2, "x").replacen('{', r#"{"joined":"x","#, 1),
            l("L5", 2, "x").replacen('{', r#"{"joined":{"a":1.5},"#, 1),
            l("L5", 2, "x").replacen('{', r#"{"engineers":null,"#, 1),
            l("L5", 2, "x").replacen('{', r#"{"area":1,"#, 1),
            l("L5", 2, "x").replacen('{', r#"{"facets":[1],"#, 1),
            l("L5", 2, "x").replace(r#""situations":[]"#, r#""situations":["\ud800"]"#),
            l("L5", 2, "x").replace(r#""history":[]"#, r#""history":[1e999]"#),
            l("L5", 2, "x").replace(r#""history":[]"#, r#""history":[{"a":"\udc00"}]"#),
            l("L5", 2, "x").replace(r#""repo":"r""#, r#""repo":null"#),
            // Taken: escapes, a map of engineers' joins, a history of anything `Value` reads.
            l("L6", 1, "six"),
            l("L6", 2, "x")
                .replace(r#""repo":"r""#, r#""repo":"r\u00e9po \"x\"""#)
                .replacen('{', r#"{"joined":{"e\n":-3},"engineers":["\u0041"],"#, 1)
                .replace(r#""history":[]"#, r#""history":[{"a":[1,2.5,null,true,"\t"]},-1]"#),
        ];
        let real = crate::jsonl::store_lines(&["lessons.jsonl"]);
        let personal = crate::jsonl::store_lines(&[crate::reach::PERSONAL_FILE]);
        let set = |v: Vec<Lesson>| {
            let mut v: Vec<(i64, String)> = v.iter().map(|l| (l.origin_ms, serde_json::to_string(l).unwrap())).collect();
            v.sort();
            v
        };
        for mut lines in [edges.clone(), real.clone(), personal, [&real[..], &edges[..]].concat()] {
            for _ in 0..2 {
                std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
                let got = lessons(&path);
                assert!(got.is_sorted_by_key(|l| l.origin_ms));
                let whole = lessons_whole(&path);
                let want: HashMap<String, (u32, String)> = whole.iter().map(|l| (l.id.clone(), (l.version, l.repo.clone()))).collect();
                assert_eq!(stored(&path), want);
                assert_eq!(set(got), set(whole));
                lines.reverse();
            }
        }
        std::fs::write(&path, edges.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        let got: Vec<(String, u32, String)> = lessons(&path).into_iter().map(|l| (l.id, l.version, l.question)).collect();
        let want = [("L1", 2, "one, merged again"), ("L2", 3, "two, escaped"), ("L3", 4, "x"), ("L4", 3, "four"), ("L5", 1, "five"), ("L6", 2, "x")];
        assert_eq!(got, want.map(|(i, v, q)| (i.to_string(), v, q.to_string())));
        let _ = std::fs::remove_dir_all(home);
    }

    fn temp_home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-learn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(id: &str, session: &str, ms: i64, engineer: &str, correction: &str) -> Episode {
        Episode { ms, session: session.into(), engineer: engineer.into(), ..ep(id, correction) }
    }

    fn asked(home: &Path, session: &str, ms: i64, ids: &[&str]) {
        let o = outcome::Outcome {
            kind: outcome::ASKED.into(),
            session: session.into(),
            lessons: ids.iter().map(|i| i.to_string()).collect(),
            ms,
            repo: "r".into(),
            ..Default::default()
        };
        outcome::append(&home.join("outcomes.jsonl"), &o).unwrap();
    }

    fn regret_at(id: &str, decision_ms: i64) -> Episode {
        let r = regret::Regret { decision_session: "s-dec".into(), decision_ms, signals: vec!["subject".into()], ..regret::Regret::default() };
        Episode { kind: regret::KIND.into(), regret: Some(r), ..at(id, "s-fix", 100, "bob@x", "Fixed later (3d, subject): fix: take the lock") }
    }

    /// The model's verdict on a regret: a lesson, or (`lesson` false) not one.
    fn regret_ask(lesson: bool) -> impl Fn(&str) -> Option<Value> {
        move |_| {
            Some(json!({"is_lesson": lesson, "question": "Before reading a shared flag, has a writer been considered?", "situations": [],
            "consequence": "a race", "same_as": "", "supersedes": []}))
        }
    }

    #[test]
    fn a_settled_lesson_says_why_the_judge_gave_it_no_verdict() {
        let home = temp_home("unjudged");
        asked(&home, "s1", 10, &["A", "B", "C", "D"]);
        let ignored =
            outcome::Outcome { kind: outcome::IGNORED.into(), session: "s1".into(), lessons: vec!["A".into()], ms: 12, repo: "r".into(), ..Default::default() };
        outcome::append(&home.join("outcomes.jsonl"), &ignored).unwrap();
        std::fs::create_dir_all(home.join("state")).unwrap();
        let ctx = "#borg-asked A,B,C,D @0123456789ab\n#borg-judged B=pending\n#borg-judged B=pending\n#borg-unjudged C why=slots\n";
        std::fs::write(home.join("state/s1.ctx"), ctx).unwrap();
        learn_in(&home, Some("s1"), &fake_ask, true, 100);
        let why: Vec<(String, String)> = outcome::read(&home.join("outcomes.jsonl"))
            .into_iter()
            .filter(|o| o.kind == outcome::NOT_CORRECTED)
            .map(|o| (o.lessons.join(","), o.reason))
            .collect();
        let want = [("A", outcome::UNJUDGED_NONE), ("B", outcome::UNJUDGED_TRIES), ("C", outcome::UNJUDGED_SLOTS), ("D", outcome::UNJUDGED_NO_CALL)];
        assert_eq!(why, want.map(|(l, r)| (l.to_string(), r.to_string())));
        let _ = std::fs::remove_dir_all(home);
    }

    /// Settle waits for a session's end: idle by the log (no ask or episode for a day) is not enough while
    /// its state file is still being written.
    #[test]
    fn an_idle_session_still_working_is_not_settled() {
        let home = temp_home("open");
        asked(&home, "s1", 10, &["A"]);
        std::fs::create_dir_all(home.join("state")).unwrap();
        std::fs::write(home.join("state/s1.ctx"), "a prompt just now\n").unwrap();
        let now = now_ms();
        learn_in(&home, None, &fake_ask, true, now);
        assert!(results(&home).is_empty(), "still open: {:?}", results(&home));
        // A day after its last line, it ended.
        learn_in(&home, None, &fake_ask, true, now + outcome::IDLE_MS + 60_000);
        assert_eq!(results(&home), [(outcome::NOT_CORRECTED.into(), "s1".into(), "A".into())]);
        let _ = std::fs::remove_dir_all(home);
    }

    /// Which stores a `borg learn` learns for their idle sessions (`idle_stores`) comes from each store's
    /// last settle: its log as it read it and when a session may next be due, its state file's quiet
    /// included, so a session idle by the log but still open is not learned at every session end; a
    /// record appended since brings it forward, a rewritten log is tested whole.
    #[test]
    fn a_store_is_learned_for_its_idle_sessions_only_when_its_last_settle_says_one_may_be_due() {
        let home = temp_home("settle-mark");
        let may = |now: i64| may_settle(&home, now);
        assert!(!may(i64::MAX), "no outcome log: nothing to settle");
        asked(&home, "s1", 10, &["A"]);
        assert!(!may(9 + outcome::IDLE_MS) && may(10 + outcome::IDLE_MS), "no mark: the log itself");
        // s1's state file is fresh: idle by the log, still open. The settle leaves it, and its mark says
        // when its state file is quiet.
        std::fs::create_dir_all(home.join("state")).unwrap();
        std::fs::write(home.join("state/s1.ctx"), "working\n").unwrap();
        let now = now_ms();
        learn_in(&home, None, &fake_ask, true, now);
        assert!(results(&home).is_empty());
        let mark = SettleMark::read(&home).unwrap();
        assert!(mark.due >= now + outcome::IDLE_MS - 60_000, "due once its state file is quiet: {mark:?}");
        assert!(!may(now) && !may(now + outcome::IDLE_MS - 120_000), "not at every learn while it works");
        assert!(may(mark.due));
        // The mark alone decides while the log is unchanged: a mark that says none is due holds.
        SettleMark { log: mark.log, due: i64::MAX }.write(&home);
        assert!(!may(i64::MAX - 1));
        // A record appended since brings it forward: an old ask of another session.
        asked(&home, "s2", 20, &["B"]);
        assert!(may(20 + outcome::IDLE_MS) && !may(19 + outcome::IDLE_MS));
        // Settled: nothing open, nothing due.
        std::fs::remove_file(home.join("state/s1.ctx")).unwrap();
        learn_in(&home, None, &fake_ask, true, now + 2 * outcome::IDLE_MS);
        assert_eq!(results(&home).len(), 2);
        assert_eq!(SettleMark::read(&home).map(|m| m.due), Some(i64::MAX));
        assert!(!may(i64::MAX - 1));
        // A log rewritten shorter (an erase) is tested whole.
        std::fs::write(home.join("outcomes.jsonl"), "").unwrap();
        asked(&home, "s3", 30, &["C"]);
        assert!(may(30 + outcome::IDLE_MS));
        let _ = std::fs::remove_dir_all(home);
    }

    /// A regret is a correction of the deciding session's work too: the lesson it merges into, graded
    /// applying in that session before the decision and never asked there, was a question needed and not
    /// asked.
    #[test]
    fn a_regret_merged_into_a_lesson_graded_but_not_asked_before_the_decision_is_a_miss() {
        let home = temp_home("regret-miss");
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "ann@x", "use the lock on the flag")).unwrap();
        learn_in(&home, Some("s0"), &fake_ask, true, 2);
        let graded = |ms: i64| outcome::Outcome {
            kind: outcome::GRADED.into(),
            session: "s-dec".into(),
            lessons: vec!["Le0".into()],
            ms,
            repo: "r".into(),
            grades: vec![2],
            ..Default::default()
        };
        for g in [graded(10), graded(30)] {
            outcome::append(&home.join("outcomes.jsonl"), &g).unwrap();
        }
        append_jsonl(&home.join("episodes.jsonl"), &regret_at("R1", 20)).unwrap();
        let merge = |_: &str| Some(json!({"is_lesson": true, "question": "Q", "situations": [], "consequence": "c", "same_as": "Le0", "supersedes": []}));
        learn_in(&home, None, &merge, true, 200);
        let missed: Vec<(String, String, i64, String)> = outcome::read(&home.join("outcomes.jsonl"))
            .into_iter()
            .filter(|o| o.kind == outcome::MISSED)
            .map(|o| (o.lessons.join(","), o.session, o.ms, o.cause))
            .collect();
        assert_eq!(missed, [("Le0".to_string(), "s-dec".to_string(), 20, "R1".to_string())]);
        learn_in(&home, None, &merge, true, 300);
        assert_eq!(outcome::read(&home.join("outcomes.jsonl")).iter().filter(|o| o.kind == outcome::MISSED).count(), 1, "once");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_regret_blames_lessons_asked_before_the_decision_once() {
        let regretted = |home: &Path| -> Vec<(String, String, f64, String)> {
            outcome::read(&home.join("outcomes.jsonl"))
                .into_iter()
                .filter(|o| o.kind == outcome::REGRETTED)
                .map(|o| (o.lessons.join(","), o.session, o.credit, o.cause))
                .collect()
        };
        let setup = |name: &str, e: Episode| {
            let home = temp_home(name);
            asked(&home, "s-dec", 10, &["Le0", "Le1"]);
            asked(&home, "s-dec", 50, &["Le2"]);
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
            home
        };
        let home = setup("regret", regret_at("R1", 20));
        assert_eq!(learn_in(&home, None, &regret_ask(true), true, 200), (1, 0, 0));
        let got = regretted(&home);
        assert_eq!(
            got,
            [("Le0".into(), "s-dec".into(), 0.25, "R1".into()), ("Le1".into(), "s-dec".into(), 0.25, "R1".into())],
            "Le2 was asked after the decision"
        );
        let before = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        learn_in(&home, None, &regret_ask(true), true, 300);
        assert_eq!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap(), before, "credited once");
        let _ = std::fs::remove_dir_all(home);
        // Not a lesson, no decision time, not tracking: nothing is blamed.
        let home = setup("regret-no", regret_at("R1", 20));
        learn_in(&home, None, &regret_ask(false), true, 200);
        assert!(regretted(&home).is_empty(), "not a lesson");
        let _ = std::fs::remove_dir_all(home);
        let home = setup("regret-old", regret_at("R1", 0));
        learn_in(&home, None, &regret_ask(true), true, 200);
        assert!(regretted(&home).is_empty(), "a regret from before decision times were kept");
        let _ = std::fs::remove_dir_all(home);
        let home = setup("regret-untracked", regret_at("R1", 20));
        learn_in(&home, None, &regret_ask(true), false, 200);
        assert!(regretted(&home).is_empty(), "BORG_LEARN=off writes nothing");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn records_outcomes_of_asked_lessons() {
        let home = temp_home("outcomes");
        // Session s0 teaches lessons Le0 (TOCTOU) and Le1 (spec).
        for e in [at("e0", "s0", 1, "ann@x", "check TOCTOU on the flag"), at("e1", "s0", 2, "", "check against the spec")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        assert_eq!(learn_in(&home, Some("s0"), &fake_ask, true, 3), (2, 0, 0));
        assert!(outcome::read(&home.join("outcomes.jsonl")).is_empty(), "nothing asked, nothing settled");
        // s1: both asked at 10; the TOCTOU concern is corrected again at 20 (merged into Le0).
        // Le1 asked again after that correction, which must not count as corrected.
        asked(&home, "s1", 10, &["Le0", "Le1"]);
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s1", 20, "bob@x", "flag still racy merge:Le0")).unwrap();
        asked(&home, "s1", 30, &["Le1"]);
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, true, 40), (0, 1, 0));
        let result: Vec<(String, String, i64)> =
            outcome::read(&home.join("outcomes.jsonl")).into_iter().filter(|o| o.kind != outcome::ASKED).map(|o| (o.kind, o.lessons.join(","), o.ms)).collect();
        assert_eq!(result, [(outcome::CORRECTED.into(), "Le0".into(), 20), (outcome::NOT_CORRECTED.into(), "Le1".into(), 40)]);
        // Re-running learn for the same session appends nothing: deterministic and idempotent.
        let before = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        learn_in(&home, Some("s1"), &fake_ask, true, 50);
        assert_eq!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap(), before);
        // Engineers accumulate on the merged lesson.
        let l0 = lessons(&home.join("lessons.jsonl")).into_iter().find(|l| l.id == "Le0").unwrap();
        assert_eq!(l0.engineers, ["ann@x", "bob@x"]);
        // The same email in another case is the same engineer: not added, no join recorded.
        append_jsonl(&home.join("episodes.jsonl"), &at("e3", "s2", 60, "Ann@X", "flag racy again merge:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s2"), &fake_ask, true, 70), (0, 1, 0));
        let l0 = lessons(&home.join("lessons.jsonl")).into_iter().find(|l| l.id == "Le0").unwrap();
        assert_eq!((l0.engineers.as_slice(), l0.joined.get("Ann@X")), (&["ann@x".to_string(), "bob@x".to_string()][..], None));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn idle_sessions_settle_without_their_end_hook() {
        let home = temp_home("idle");
        for e in [at("e0", "s0", 1, "", "check TOCTOU on the flag"), at("e1", "s0", 2, "", "check against the spec")] {
            append_jsonl(&home.join("episodes.jsonl"), &e).unwrap();
        }
        learn_in(&home, Some("s0"), &fake_ask, true, 3);
        // s1 and s3 never send `end`. s1 asks both and is corrected on Le0; s3 asks Le0, no correction.
        asked(&home, "s1", 10, &["Le0", "Le1"]);
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s1", 20, "", "flag still racy merge:Le0")).unwrap();
        asked(&home, "s3", 5, &["Le0"]);
        let idle = 20 + outcome::IDLE_MS;
        let results = || -> Vec<(String, String, String)> {
            outcome::read(&home.join("outcomes.jsonl"))
                .into_iter()
                .filter(|o| o.kind != outcome::ASKED)
                .map(|o| (o.kind, o.session, o.lessons.join(",")))
                .collect()
        };
        let not = |s: &str, l: &str| (outcome::NOT_CORRECTED.to_string(), s.to_string(), l.to_string());
        // s2 ends a day later: its own ask settles, and idle s3; s1 not: it is still open (its state file
        // is fresh), so its episode is still pending.
        let ctx = home.join("state/s1.ctx");
        std::fs::create_dir_all(ctx.parent().unwrap()).unwrap();
        std::fs::write(&ctx, "").unwrap();
        asked(&home, "s2", idle - 1, &["Le1"]);
        learn_in(&home, Some("s2"), &fake_ask, true, idle);
        assert_eq!(results(), [not("s3", "Le0"), not("s2", "Le1")]);
        // s1 goes quiet; a plain `borg learn` folds e2 in and settles s1 too, so s1 gives both kinds of outcome.
        std::fs::remove_file(&ctx).unwrap();
        assert_eq!(learn_in(&home, None, &fake_ask, true, idle), (0, 1, 0));
        let corrected = (outcome::CORRECTED.to_string(), "s1".to_string(), "Le0".to_string());
        assert_eq!(results(), [not("s3", "Le0"), not("s2", "Le1"), corrected.clone(), not("s1", "Le1")]);
        // A fresh session is not settled, and re-running appends nothing.
        asked(&home, "s4", idle, &["Le1"]);
        learn_in(&home, None, &fake_ask, true, idle + 1);
        assert_eq!(results().len(), 4);
        let _ = std::fs::remove_dir_all(home);
    }

    /// A session whose live lock another process holds (a session-end pass still judging it) is not
    /// settled under it; once the lock is gone, it is.
    #[test]
    fn a_session_another_pass_still_judges_is_not_settled_under_it() {
        let home = temp_home("held-lock");
        asked(&home, "s2", 10, &["Le1"]);
        let ctx = home.join("state/s2.ctx");
        std::fs::create_dir_all(ctx.parent().unwrap()).unwrap();
        std::fs::write(crate::live::lock_file(&ctx), format!("{} {}\n", std::process::id(), now_ms())).unwrap();
        let settled = || outcome::read(&home.join("outcomes.jsonl")).into_iter().filter(|o| o.kind == outcome::NOT_CORRECTED).count();
        learn_in(&home, Some("s2"), &fake_ask, true, 20);
        assert_eq!(settled(), 0, "held: not settled");
        std::fs::remove_file(crate::live::lock_file(&ctx)).unwrap();
        learn_in(&home, Some("s2"), &fake_ask, true, 30);
        assert_eq!(settled(), 1, "let go: settled");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_quiet_sessions_episodes_are_learned_by_another_sessions_end() {
        let home = temp_home("quiet");
        // s1 never ends; the transcript sweep added its last correction after it went quiet (sweep.rs `idle`).
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s1", 10, "", "check TOCTOU on the flag")).unwrap();
        // s9 is busy (an episode an hour ago) and open; s2 ends now.
        append_jsonl(&home.join("episodes.jsonl"), &at("e1", "s9", 10 + outcome::IDLE_MS, "", "check against the spec")).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &at("e2", "s2", 20 + outcome::IDLE_MS, "", "no, keep the cache")).unwrap();
        let now = 30 + outcome::IDLE_MS;
        // While s1's state file is fresh it is open, and waits for its own end.
        let ctx = home.join("state/s1.ctx");
        std::fs::create_dir_all(ctx.parent().unwrap()).unwrap();
        std::fs::write(&ctx, "").unwrap();
        assert_eq!(learn_in(&home, Some("s2"), &fake_ask, true, now), (1, 0, 0), "s2's own episode only");
        // Quiet: s2's end learns it too; busy s9 still waits.
        std::fs::remove_file(&ctx).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &at("e3", "s3", 25 + outcome::IDLE_MS, "", "no, the other crate")).unwrap();
        assert_eq!(learn_in(&home, Some("s3"), &fake_ask, true, now), (2, 0, 0), "s3's own and quiet s1's");
        let learned: HashSet<String> = lessons(&home.join("lessons.jsonl")).into_iter().flat_map(|l| l.episodes).collect();
        assert!(learned.contains("e0") && !learned.contains("e1"), "{learned:?}");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn no_outcomes_written_without_tracking() {
        let home = temp_home("off");
        append_jsonl(&home.join("episodes.jsonl"), &at("e0", "s0", 1, "", "check TOCTOU")).unwrap();
        learn_in(&home, Some("s0"), &fake_ask, true, 2);
        asked(&home, "s1", 10, &["Le0"]);
        let before = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        append_jsonl(&home.join("episodes.jsonl"), &at("e1", "s1", 20, "", "TOCTOU again merge:Le0")).unwrap();
        assert_eq!(learn_in(&home, Some("s1"), &fake_ask, false, 30), (0, 1, 0));
        assert_eq!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap(), before);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn failed_model_calls_leave_episodes_waiting_and_stop_early() {
        let home = temp_home("failed");
        for i in 0..5 {
            append_jsonl(&home.join("episodes.jsonl"), &at(&format!("e{i}"), "s0", i, "", &format!("check case {i}"))).unwrap();
        }
        asked(&home, "s0", 0, &["Lx"]);
        let calls = std::cell::Cell::new(0);
        let down = |_: &str| -> Option<Value> {
            calls.set(calls.get() + 1);
            None
        };
        // Quota hit: nothing is marked "not a lesson", the run gives up after MAX_FAILURES calls,
        // and the session is not settled while its episodes wait.
        assert_eq!(learn_in(&home, Some("s0"), &down, true, 1 + outcome::IDLE_MS), (0, 0, 5));
        assert_eq!(calls.get(), MAX_FAILURES);
        assert!(!home.join("episodes-not-lessons.txt").exists());
        assert!(outcome::read(&home.join("outcomes.jsonl")).iter().all(|o| o.kind == outcome::ASKED));
        // The model is back: the next run retries every episode.
        assert_eq!(learn_in(&home, Some("s0"), &fake_ask, true, 2 + outcome::IDLE_MS), (5, 0, 0));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn area_and_supersedes_come_from_the_same_call() {
        let lib = vec![
            generalise(&ep("e1", "use a lock here"), &[], &|_| {
                Some(json!({"is_lesson": true, "question": "Is the flag guarded by a lock?", "situations": ["flag across threads"],
                    "consequence": "race", "same_as": "", "area": "Concurrency", "supersedes": ["Lnope"]}))
            })
            .unwrap()
            .unwrap(),
        ];
        assert_eq!(lib[0].area, "concurrency", "case-insensitive; normalised");
        assert!(lib[0].supersedes.is_empty(), "an id the model was not shown is dropped");
        // A lesson without an area (older store, or a model that ignores it) is "other".
        let old: Lesson = serde_json::from_str(
            r#"{"id":"L","origin_ms":1,"repo":"r","question":"q","situations":[],"consequence":"c",
            "support":1,"episodes":[],"history":[],"version":1}"#,
        )
        .unwrap();
        assert_eq!((old.area.as_str(), old.supersedes.len()), ("other", 0));
        let id = lib[0].id.clone();
        let reversed = generalise(&ep("e2", "no, the lock is wrong here, use the atomic flag"), &lib, &move |_| {
            Some(json!({"is_lesson": true, "question": "Is a lock-free atomic enough for the flag?", "situations": ["flag across threads"],
                "consequence": "lock contention", "same_as": "", "area": "made-up", "supersedes": [id.clone()]}))
        })
        .unwrap()
        .unwrap();
        assert_eq!((reversed.area.as_str(), reversed.supersedes.clone()), ("other", vec![lib[0].id.clone()]));
        assert!(!serde_json::to_string(&lib[0]).unwrap().contains("supersedes"), "empty supersedes stays off the line");
        // The merge target is never superseded; a merge keeps what the old version superseded.
        let (rid, lid) = (reversed.id.clone(), lib[0].id.clone());
        let merged = generalise(&ep("e3", "again: atomic, not a lock"), &[lib[0].clone(), reversed.clone()], &move |_| {
            Some(json!({"is_lesson": true, "question": "Is a lock-free atomic enough?", "situations": ["flag across threads"],
                "consequence": "lock contention", "same_as": rid.clone(), "area": "concurrency", "supersedes": [rid.clone(), lid.clone()]}))
        })
        .unwrap()
        .unwrap();
        assert_eq!((merged.id.as_str(), merged.version, merged.supersedes.clone()), (reversed.id.as_str(), 2, vec![lib[0].id.clone()]));
    }

    #[test]
    fn new_lesson_then_merge_keeps_history() {
        let first = generalise(&ep("e1", "carefully check TOCTOU on the atomic flags"), &[], &|_| {
            Some(json!({"is_lesson": true, "question": "Is every check-then-act on a shared flag TOCTOU-safe?",
                "situations": ["check-then-act on a shared mutable flag across threads"], "consequence": "race", "same_as": ""}))
        })
        .unwrap()
        .unwrap();
        assert_eq!((first.version, first.support), (1, 1));
        let id = first.id.clone();
        let merged = generalise(&ep("e2", "again: the closed flag check is racy"), std::slice::from_ref(&first), &move |p| {
            assert!(p.contains(&id), "the similar lesson must be offered for merging");
            Some(json!({"is_lesson": true, "question": "Is each check-then-act on shared flags atomic or harmless on race?",
                "situations": ["check-then-act on a shared mutable flag across threads"], "consequence": "race", "same_as": id}))
        })
        .unwrap()
        .unwrap();
        assert_eq!((merged.id.as_str(), merged.version, merged.support, merged.history.len()), (first.id.as_str(), 2, 2, 1));
        let skipped =
            generalise(&ep("e3", "stop"), &[], &|_| Some(json!({"is_lesson": false, "question": "", "situations": [], "consequence": "", "same_as": ""})));
        assert!(matches!(skipped, Ok(None)), "a verdict: not a lesson");
        assert_eq!(generalise(&ep("e4", "no, the lock"), &[], &|_| None).map(|_| ()), Err(AskFailed), "no answer is no verdict");
        let malformed = generalise(&ep("e5", "no, the lock"), &[], &|_| Some(json!({"error": "rate limited"})));
        assert_eq!(malformed.map(|_| ()), Err(AskFailed));
    }
}
