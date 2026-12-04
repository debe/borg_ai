//! Forgetting: `borg memory forget`, the total erase of lessons and episodes from this machine's store.
//!
//! A tombstone hides a lesson and dormancy stops delivering it, but both leave its text in the logs.
//! `borg memory forget <id>...` removes it: a secret, a customer's name, or a wrong or private lesson
//! that came in by accident. The text is gone afterwards, so the erase cannot be undone; without
//! `--apply` it is a dry run that lists every file it would change.
//!
//! **What is erased.** A lesson id erases every version of the lesson, team and personal, and the
//! episodes it lists. An episode id erases the episode and every lesson that lists it. Both rules apply
//! again to what they reach: a lesson that shares an erased episode goes too, else its text would keep
//! what the episode said, and an episode a gone lesson leaves behind would be learned into a new lesson
//! by the next `borg learn`. The dry run names every lesson and episode reached.
//!
//! **Where.** Each file is one streaming pass; a line left alone is copied as its bytes, and a file left
//! alone is only read.
//! - `lessons.jsonl`, `personal.jsonl`: every line of an erased lesson, tombstones included.
//! - `episodes.jsonl`, `candidates.jsonl`, `candidates-judged.jsonl`: the erased episodes' lines.
//! - `constraints.jsonl`: the constraints ratified from an erased lesson (their `lesson`). Their own ids
//!   are erased with it (`ratified`): conscience.rs delivers a constraint under its id, so the judge's
//!   reasons, a hook's answer and the statistics about it name that id, never the lesson's. A constraint
//!   asked for by that id is erased alone, its lesson staying (that lesson may never have reached here).
//! - `reasoning.jsonl`: the excerpts naming an erased episode (`episodes`). `cues.jsonl`: the lessons' cues.
//! - `outcomes.jsonl`: every line stays, with its ids and counts (the engineer's decision: verdicts stay
//!   under the opaque lesson id). Only the judge's `reasons` and the check's `whys` aligned with an erased
//!   lesson are cleared; that line alone is written anew, its other fields keeping their bytes.
//! - `queen/queue.jsonl`, `steer/inbox.jsonl`, `mesh/quarantine.jsonl`, `mesh/directives.jsonl`: every
//!   line that names an erased id as a whole token (`names`). In the queen's queue also the question,
//!   asked and answered, that an erased lesson written from a queen answer (`queen-<decision key>`) came
//!   from, by its `decision_key`: those lines name only their own `q` id.
//! - The state files (`state/`, and `BORG_STATE`'s): the same, except a hook's marker of ids (every
//!   `#borg-` line but the three with text, `TEXT_MARKERS`: `#borg-asked L1,L2 @check`, `#borg-p
//!   L1=0.5,L2=0.25`), which stays: the other lessons on it keep their asks, propensities and checks, and
//!   the erased id is opaque there as in the outcomes. A session's queue and cost files (`ID_FILES`) hold
//!   ids and counts alone and are left as they are. In a state file of an erased episode's session, each
//!   line that holds its words goes too (its prompt lines carry no id); its markers of ids stay, so a
//!   session still running keeps what it asked and checked.
//! - `presence/<session>.json` (presence.rs, what `borg top` shows of a session for a day): its `prompt`,
//!   the first line of the session's latest prompt, is cleared when it is an erased episode's (that line
//!   of its words, or its words, in its session); the record's other fields keep their bytes. The copy
//!   the mesh already carried to peers is out of this release's reach.
//! - `stats/events.jsonl` and `stats/backfill.jsonl`: every event stays, with its kind, ids and counts,
//!   as the outcome lines do, so the rollups the mesh publishes (stats.rs `rollup`, which never folds the
//!   text) keep their counts. Only the `text` is cleared of an event that names an erased id or a removed
//!   queen question; of an erased episode's own event, a correction, veto or repeated veto, at its
//!   session and ms with the episode's words as its text (`OWN_EVENTS`: an import writes many episodes at
//!   one session and ms, and the text tells them apart); and of a review finding's, at its session with
//!   the episode's fix subject as its text (`review_fix.rs` `record`).
//! - In every file, a line that does not parse (torn by a crash or a full disk, or not UTF-8) and names
//!   an erased id as a whole token goes: every reader skips it, and it may hold the text.
//! - The copies borg leaves beside a file (`lessons.jsonl.bak-*`, `episodes.jsonl.before-move-*`,
//!   `outcomes.jsonl.bak-*`, and a mesh quarantine's `<log>.quarantine-tmp`, borg-mesh origin.rs, which
//!   a quarantine that stopped midway leaves): rewritten the same way. A copy of a file whose writers
//!   lock it is rewritten under that file's lock, as the file is: a quarantine holds its log's lock while
//!   it writes the copy, then renames it over the log. This module's own leftover temporary files, beside
//!   any file it rewrites, are deleted.
//! - Derived: `beliefs*.bin` and `select-summary.json` are deleted when the outcome log changed, since
//!   their checks miss an edit that keeps a log's length (facts.rs, select/summary.rs `read_at`). A
//!   summary a hook or `borg learn` folded from the old log and saves afterwards, without a lock, names
//!   that log's inode (select/summary.rs `Summary::log`) and is never resumed. The
//!   vector index is dropped and rebuilt when it holds an erased lesson. `reach-plan.json` is deleted when
//!   it names one. `mesh/origins.jsonl` loses the records of the synced lines removed.
//!
//! **The record.** Once every rewrite succeeded, the erase appends one line to `erased.jsonl` ([`FILE`];
//! local in this release): `{"kind": "erase", "ms", "by", "lessons", "episodes": [{"id", "session",
//! "ms", "words", "from_call"?, "prompt"?}], "hashes", "at"?}`. It holds no text: the ids, each episode's
//! session, time and words key (learn.rs `words_key`), the blake3 of every synced-log line removed
//! (borg-mesh lines.rs `hash`), and `at`, the outcome log's length right after its rewrite. [`Erased`] reads it,
//! and every path that could bring an erased item back consults it: learn.rs `Known::holds` (the
//! transcript sweep, `borg assimilate`, the candidates), notes/regret.rs `Held` (the regret episodes of
//! git history and `review_fix.rs`'s review findings), the learned set (`learned_episodes`, `borg learn`'s
//! done set), conscience.rs `load_unweighted_with` and its constraints (a line received or imported again
//! is never delivered), `assimilate_dir.rs`'s import, and cues.rs `fill` (an answer for a lesson erased
//! while the model ran is not written). A recapture matches by id, by session and words,
//! or, for a prompt's episode, by a prompt of its session within learn.rs `SAME_MS`, as `Known::holds`
//! matches a held one. The selection replay counts graded records before `at` as "before an erase"
//! (select/replay.rs P1), since the rewrite moved the byte offsets their summary keys name.
//!
//! **Out of reach.** The dry run lists what the erase cannot change: the peers' copies of the synced
//! logs when the collective syncs over the mesh (erases travel only in a later release, so the next sync
//! brings the erased lines back to disk here, where the guards above keep them from delivery), the
//! messages to or from an erased episode's session (`messages.jsonl`, until msg.rs `TTL_MS`), the
//! harness's transcripts (of the episode's session and of the sessions an erased lesson was delivered
//! to), lessons an outside store absorbed, hand-off briefs on the repos' remotes and git notes, and the
//! other collective a lesson `borg move` took here or away holds its text in (moves.rs: it keeps its id
//! there; this store names where it came from in `PLACED_FILE`, and only that it went for one moved away).
//!
//! **Safety.** One erase runs at a time (the lock of `erasing.json`, which only an erase takes). It is
//! planned under the store's locks (`lessons.jsonl`, then `episodes.jsonl` and `candidates.jsonl`, the
//! order `borg learn` takes them) and applied there. Before the first rewrite the
//! plan goes to `erasing.json` ([`PENDING`], the record without `at`, synced with its directory), which
//! [`Erased`] reads too: an erase stopped midway still keeps everything it reached from coming back, and
//! running it again finishes it. It is written again when a writing pass removes synced lines the passes
//! before it did not see (appended meanwhile), so it holds every hash removed. One stopped after the outcome log's rewrite but before `erasing.json`
//! got `at` gets the log's length when run again: it may count a few later records as before the erase,
//! and fails none. One that cannot be read stops the next run (and its dry run says so) rather than
//! being dropped. A file a dry run cannot read stops it with that file's error, and the exit code 1.
//! Each rewrite writes a temporary file, synced, and renames it over the original; the temporary file is
//! removed on any failure, and no backup with the text is kept. The record is appended last, after a
//! line end when a failed append left the file's last line without one, and synced; `erasing.json` is
//! removed only once the record reads back, so an erase whose record was torn or lost stays pending.
//!
//! Two kinds of file wait until the store's locks are let go, so the erase never holds one lock while it
//! waits for another that a writer holding the second asks for (the transcript sweep holds a session's
//! `.swept` and then records into `episodes.jsonl`). A file whose writers lock it (its `<file>.lock`
//! exists, live.rs `locked`: a session's state, the steering inbox) is rewritten under that lock alone,
//! and only when a pass without writing, under the store's locks, finds it changing. The outcome log is
//! rewritten under the selection's decision lock (hook.rs `decide_lock`), which a check holds while it
//! reads the log's tail into the summary and appends the graded record naming it; the summary and the
//! beliefs derived from the log are deleted under it too, and only then does `erasing.json` get `at`.
//! A check that cannot take that lock in time falls back to the fixed rule. The statistics and origin
//! records are passed again when these later passes find queen questions or synced lines the first did
//! not. The episode files (`episodes.jsonl`, the candidates and their copies) are rewritten last, under
//! their locks taken again in `borg learn`'s order: the state, presence and statistics passes match by
//! the erased episodes' words, which only these lines hold, so an erase stopped before them still finds
//! the words when run again.
//!
//! Writers that append without a lock (outcome.rs `append`, the statistics, the constraints and
//! reasoning, the mesh's merge) are caught by the reader of the old file: the lines appended while the
//! pass ran, and those that reach the old file after the rename through a handle opened before it, are
//! read from it after the rename, judged, and appended to the new file. A file replaced, moved or cut
//! shorter before the rename is passed again, and so is one that grew past a last line without its end
//! (a writer finished that line, whose halves would be judged apart), and one written anew in place
//! (hook.rs writes a session's `.lastprompt` and `.task` so, without a lock), which keeps its inode and
//! may leave it longer: as follow.rs `follow` trusts an extension, the `follow::GUARD` bytes before the
//! end the pass read must still read the same. A line an appending writer adds to the old file after
//! its last read is lost, and so is what one writing in place writes between that check and the rename;
//! each window is a few instructions.
//!
//! presence.rs `touch` rewrites a session's presence record without a lock, carrying its `prompt` over
//! to the next event. A hook of an erased episode's session that read the record before the erase's
//! rename and renames its own after it brings the prompt's first line back; the session's later events
//! carry it until its next prompt, or presence.rs drops the record after a day. The window is one hook's
//! read to rename, and only for a session that runs while its own episode is erased.
//!
//! **Cost.** The ids, keys and hashes go into hash sets first. Each pass is one stream over its file,
//! O(its bytes), with O(1) lookups per line (per token for the token rule), never O(lines × ids). A
//! changed file is written once, whole; its bytes before the first changed line are read twice (the
//! pass, then the copy into the new file), so a changed file is read up to twice. A file left as it was
//! is only read. A plan reads the lessons files twice (their episode lists for the closure, then the
//! rule), the episode files twice (the erased episodes' keys and words, then the rule) and the
//! constraints twice (the ids ratified from an erased lesson or asked for as their own, then the
//! rule); a line of the lessons and episodes is parsed whole only when its id is erased. The files a
//! rule cannot change are not passed:
//! the lessons, cues, constraints and outcome log when no lesson is erased, the episode files and the
//! reasoning when no episode is (nor read for keys), the origin records when no synced line is removed;
//! a line of the outcome log is parsed only when it names an erased lesson. `--apply` plans once, under
//! the locks. Before writing it passes without writing only the synced logs (`lessons.jsonl`, the
//! constraints, the reasoning, the quarantine), for the hashes `erasing.json` holds, unless everything
//! it reaches was erased before and none is pending: only then can nothing be left, and every file is
//! passed to see. A synced log whose writers lock it (the constraints and the reasoning on a node that
//! syncs) and that this pass found changing is not passed again to see before its rewrite. So `lessons.jsonl` is read three times (four when the vector index is dropped:
//! vectors.rs `refresh` rebuilds it from the file afterwards), the constraints three times, the other
//! lessons and episode files, the reasoning and the quarantine twice, the outcome log once, and a file
//! whose writers lock it once, or twice when it changes; each plus its prefix again when it changes.
//! When everything it reaches was erased before and none is pending, every file is passed once more
//! without writing first, in place of the synced logs' pass, so each count above but theirs is one
//! higher. O(total bytes) still. Appends during a rewrite cost only their own
//! bytes (read from the old file after the rename). A rewrite starts again, reading its file whole once
//! more, only for a file replaced, moved, cut shorter or written anew in place meanwhile, or one whose
//! torn last line a writer finished (the check reads `follow::GUARD` bytes, and the pass keeps as many
//! of the last it read): at most `REWRITE_TRIES` passes, then it fails and the erase stays pending. The queue is
//! parsed per line only when a queen lesson is erased, and a line of the reasoning only when it names an
//! erased id. A statistics event's text is decoded only when its session and ms are an erased episode's,
//! or, for a review finding, its session is an erased review finding's. The closure is a breadth-first
//! walk over the lessons' episode lists, O(their total length). For what is out of reach, a plan reads
//! `messages.jsonl` and the hand-off log once each when an erased episode has a session, and
//! `absorbed.jsonl` and moves.rs `PLACED_FILE` once each when a lesson is erased.
//! `Erased::read` is one pass over `erased.jsonl`, and two failed opens when there is none; a plan reads
//! it once. While `erasing.json` exists, each look at it (`pending`, which `--apply` takes twice) scans
//! `erased.jsonl` once more for its record (`recorded`), and `--apply` scans it once more after
//! appending its record, to see it read back before `erasing.json` goes.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::facts::FxSet;
use crate::jsonl::Text;
use crate::learn;

/// The erase records of a store: one line per erase, no text (module doc).
pub const FILE: &str = "erased.jsonl";
/// An erase in progress: its record before the rewrites, removed once `FILE` holds it.
pub const PENDING: &str = "erasing.json";
/// `kind` of an erase record.
pub const KIND: &str = "erase";
/// The suffix of a rewrite's temporary file. Leftovers of a run that died are deleted by the next.
const TMP: &str = ".forget-tmp";
/// Guard: how often a rewrite starts again when its file was replaced or moved while it ran, or an
/// unlocked writer finished the line the pass read last without its end. A file replaced without pause
/// never stalls the erase; it fails, and a second run finishes.
const REWRITE_TRIES: usize = 3;

// ---------------------------------------------------------------- the record

/// One erased episode as the record keeps it: what learn.rs `Known::holds` matches a recapture by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Gone {
    pub id: String,
    /// Empty when no line of the episode was left to read (its lesson listed it, nothing else).
    pub session: String,
    pub ms: i64,
    /// learn.rs `words_key` of the correction.
    pub words: u64,
    /// A transcript named it by its tool call (learn.rs `from_call_id`): matched by its id alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_call: bool,
    /// A prompt's episode (learn.rs `prompt_episode`): a recapture also matches by a prompt of its
    /// session within learn.rs `SAME_MS`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub prompt: bool,
}

/// An erase record as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Record {
    pub kind: &'static str,
    pub ms: i64,
    pub by: String,
    pub lessons: Vec<String>,
    pub episodes: Vec<Gone>,
    /// Lower hex blake3 of each synced-log line removed (borg mesh.rs `line_hash`).
    pub hashes: Vec<String>,
    /// The outcome log's length after its rewrite; absent when the erase left it as it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// An erase record as read, borrowed from its line.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRef<'a> {
    #[serde(borrow)]
    pub kind: Cow<'a, str>,
    pub ms: i64,
    #[serde(borrow)]
    pub by: Cow<'a, str>,
    #[serde(borrow)]
    pub lessons: Vec<Text<'a>>,
    #[serde(borrow)]
    pub episodes: Vec<GoneRef<'a>>,
    #[serde(borrow)]
    pub hashes: Vec<Text<'a>>,
    #[serde(default)]
    pub at: Option<u64>,
}

/// One erased episode as read.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoneRef<'a> {
    #[serde(borrow)]
    pub id: Cow<'a, str>,
    #[serde(borrow)]
    pub session: Cow<'a, str>,
    pub ms: i64,
    pub words: u64,
    #[serde(default)]
    pub from_call: bool,
    #[serde(default)]
    pub prompt: bool,
}

impl GoneRef<'_> {
    fn owned(&self) -> Gone {
        Gone { id: self.id.to_string(), session: self.session.to_string(), ms: self.ms, words: self.words, from_call: self.from_call, prompt: self.prompt }
    }
}

/// The erase record `line` holds, if it is one borg could have written: kind `erase`, exactly the
/// record's fields, non-empty ids and every hash 64 lower hex digits. The shape check a received line
/// will pass too; it holds no field that could carry text.
#[must_use]
pub fn parse(line: &str) -> Option<RecordRef<'_>> {
    let r: RecordRef = serde_json::from_str(line).ok()?;
    let ids_ok = r.lessons.iter().all(|l| !l.trim().is_empty()) && r.episodes.iter().all(|e| !e.id.trim().is_empty());
    let hashes_ok = r.hashes.iter().all(|h| crate::mesh::lower_hex::<32>(h).is_some());
    (r.kind == KIND && ids_ok && hashes_ok).then_some(r)
}

/// An erase record as the guards read it: the fields they match by, any other ignored. `parse` refuses
/// a field it does not know, the right check for a line received from a peer; a guard must not, or a
/// record a later borg wrote with one more field would stop guarding here (an older hook binary, a
/// downgrade), and what it erased would be delivered and learned again.
#[derive(Deserialize)]
struct GuardOf<'a> {
    #[serde(borrow)]
    kind: Cow<'a, str>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    by: Cow<'a, str>,
    #[serde(borrow)]
    lessons: Vec<Text<'a>>,
    #[serde(borrow)]
    episodes: Vec<GuardGoneOf<'a>>,
    #[serde(default)]
    at: Option<u64>,
}

/// One erased episode as the guards read it.
#[derive(Deserialize)]
struct GuardGoneOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    session: Cow<'a, str>,
    ms: i64,
    words: u64,
    #[serde(default)]
    from_call: bool,
    #[serde(default)]
    prompt: bool,
}

/// The erase record `line` holds as the guards read it (`GuardOf`): kind `erase` and non-empty ids.
fn guard(line: &str) -> Option<GuardOf<'_>> {
    let r: GuardOf = serde_json::from_str(line).ok()?;
    let ids_ok = r.lessons.iter().all(|l| !l.trim().is_empty()) && r.episodes.iter().all(|e| !e.id.trim().is_empty());
    (r.kind == KIND && ids_ok).then_some(r)
}

/// What every erase of a store reached, read once (`erased.jsonl` and an erase in progress).
#[derive(Debug, Default, Clone)]
pub struct Erased {
    /// Erased lesson and episode ids. Keyed by std's `SipHash`: in a later release these strings arrive
    /// from peers, who could choose ids that collide under `FxHash` (facts.rs `Fx`).
    pub lessons: HashSet<String>,
    pub episodes: HashSet<String>,
    /// [`said_key`] of each erased episode a transcript did not name by its tool call.
    said: FxSet<u64>,
    /// The times of the erased prompts' episodes, by session.
    prompts: HashMap<String, Vec<i64>>,
    /// The outcome log's length after the latest erase that rewrote it.
    pub at: Option<u64>,
}

impl Erased {
    /// The erases of the store `home`: one pass over each of [`FILE`] and [`PENDING`], line by line; a
    /// missing file is none, a line that is not UTF-8 or no erase record (`guard`: fields it does not
    /// know are ignored) is skipped, and the other lines keep their guards.
    #[must_use]
    pub fn read(home: &Path) -> Erased {
        let mut out = Erased::default();
        for name in [FILE, PENDING] {
            each_line(&home.join(name), |line| {
                if let Some(r) = guard(line) {
                    out.add(&r);
                }
            });
        }
        out
    }

    /// The erases beside the lessons file `lessons` (which `BORG_CONSCIENCE` may move).
    #[must_use]
    pub fn beside(lessons: &Path) -> Erased {
        lessons.parent().map_or_else(Erased::default, Erased::read)
    }

    fn add(&mut self, r: &GuardOf) {
        self.lessons.extend(r.lessons.iter().map(|l| l.to_string()));
        for e in &r.episodes {
            self.episodes.insert(e.id.to_string());
            if !e.from_call && !e.session.is_empty() {
                self.said.insert(said_key(&e.session, e.words));
            }
            if e.prompt && !e.session.is_empty() {
                crate::jsonl::slot(&mut self.prompts, &e.session, Vec::new).push(e.ms);
            }
        }
        if r.at.is_some() {
            self.at = r.at;
        }
    }

    /// Whether `e` is an erased episode coming back: its id; unless it is an answer (matched by id
    /// alone), its session and words; and for a prompt's episode, an erased prompt of its session within
    /// learn.rs `SAME_MS`. As learn.rs `Known::holds` matches a held one; that, through `holds_key`, is
    /// the one way production code asks, so this shorthand is the tests' alone.
    #[cfg(test)]
    #[must_use]
    pub fn holds(&self, e: &learn::Episode) -> bool {
        let said = Said { session: &e.session, ms: e.ms, words: learn::words_key(&e.correction), prompt: learn::prompt_episode(e) };
        self.holds_key(&e.id, &said, e.via == learn::ANSWER)
    }

    /// Whether the episode `id`, said as `said` (an answer when `answer`), is an erased episode coming
    /// back: its id; unless it is an answer (matched by id alone), its session and words; and for a
    /// prompt's episode, an erased prompt of its session within learn.rs `SAME_MS`.
    #[must_use]
    pub fn holds_key(&self, id: &str, said: &Said, answer: bool) -> bool {
        self.episodes.contains(id)
            || (!answer && !self.said.is_empty() && self.said.contains(&said_key(said.session, said.words)))
            || (said.prompt && self.prompts.get(said.session).is_some_and(|t| t.iter().any(|ms| ms.abs_diff(said.ms) < learn::SAME_MS.unsigned_abs())))
    }
}

/// Where and when an episode was said, and its words key: what [`Erased::holds_key`] matches by.
#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    pub session: &'a str,
    pub ms: i64,
    /// learn.rs `words_key` of its correction.
    pub words: u64,
    /// A prompt's episode (learn.rs `prompt_episode`).
    pub prompt: bool,
}

/// `session` with `tag` and `bytes` as one key: the first 8 bytes of their blake3, so a set of them holds
/// no session string and a lookup allocates nothing.
fn key_of(session: &str, tag: u8, bytes: &[u8]) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(session.as_bytes());
    h.update(&[tag]);
    h.update(bytes);
    let mut first = [0u8; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    u64::from_le_bytes(first)
}

/// An episode's session and words as one key.
fn said_key(session: &str, words: u64) -> u64 {
    key_of(session, 0, &words.to_le_bytes())
}

/// The session and ms of an episode's own statistics events (`OWN_EVENTS`) as one key: a prefilter for
/// [`own_key`].
fn event_key(session: &str, ms: i64) -> u64 {
    key_of(session, 1, &ms.to_le_bytes())
}

/// An episode's own statistics event as one key: its session, ms and the words of its text (learn.rs
/// `words_key`). One import writes many episodes, and their events, in one session at one ms: the text
/// tells them apart.
fn own_key(session: &str, ms: i64, words: u64) -> u64 {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&ms.to_le_bytes());
    b[8..].copy_from_slice(&words.to_le_bytes());
    key_of(session, 4, &b)
}

/// A review finding's statistics event as one key: its session and text.
fn subject_key(session: &str, text: &str) -> u64 {
    key_of(session, 2, text.as_bytes())
}

/// The session of an erased review finding as one key: a prefilter for [`subject_key`], so a review
/// finding's text is decoded only in such a session.
fn finder_key(session: &str) -> u64 {
    key_of(session, 5, b"")
}

/// A presence record's prompt as one key: its session (as a file name, presence.rs `safe`) and text.
fn prompt_key(session: &str, prompt: &str) -> u64 {
    key_of(session, 3, prompt.as_bytes())
}

// ---------------------------------------------------------------- one pass over a file

/// What a pass does with one line.
enum Edit {
    Keep,
    Drop,
    Put(String),
}

/// What a pass did, or would do, to one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub removed: usize,
    pub changed: usize,
}

impl Count {
    fn any(self) -> bool {
        self.removed + self.changed > 0
    }
}

/// Removes its file when dropped, unless disarmed: a failed rewrite leaves no copy with the text.
struct TmpFile(Option<PathBuf>);

impl Drop for TmpFile {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `path`'s temporary file of a rewrite, beside it.
fn tmp_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(TMP);
    path.with_file_name(name)
}

/// The line without its end (`\n`, or `\r\n`), as borg-mesh lines.rs `split` cuts it for its hash.
fn body(line: &[u8]) -> &[u8] {
    let l = line.strip_suffix(b"\n").unwrap_or(line);
    l.strip_suffix(b"\r").unwrap_or(l)
}

/// One streaming pass over `path`, each line without its end given to `edit`. With `write`, nothing is
/// written until the first line `edit` drops or changes; from there a temporary file gets the lines read
/// before it (as their bytes, from the same open file), then the kept lines as their bytes and the
/// changed ones, and is renamed over `path` once the pass is through and `path` is still the file it
/// read; the lines appended to the old file meanwhile, and after the rename through a handle opened
/// before it, are read after the rename and appended (module doc "Safety"). It starts again, up to
/// `REWRITE_TRIES` times, only when the file was replaced, moved, cut shorter or written anew in place
/// (`Seen::still`), or grew past a last line without its end. A pass that changed nothing writes
/// nothing. Returns the counts and the file's length after (predicted without `write`). A missing file
/// is an empty one. O(bytes), one line in memory at a time; a changed file is written once, whole.
fn pass(path: &Path, write: bool, mut edit: impl FnMut(&[u8]) -> Edit) -> std::io::Result<(Count, u64)> {
    for _ in 0..REWRITE_TRIES {
        if let Some(done) = pass_once(path, write, &mut edit)? {
            return Ok(done);
        }
    }
    Err(std::io::Error::other("it kept changing while it was rewritten"))
}

/// `pass` once; None when `path` was replaced, moved, cut shorter or written anew in place while it ran,
/// or grew past a last line read without its end (nothing renamed).
fn pass_once(path: &Path, write: bool, edit: &mut impl FnMut(&[u8]) -> Edit) -> std::io::Result<Option<(Count, u64)>> {
    use std::os::unix::fs::MetadataExt;
    let src = match std::fs::File::open(path) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some((Count::default(), 0))),
        Err(e) => return Err(e),
    };
    let meta = src.metadata()?;
    if !meta.is_file() {
        return Ok(Some((Count::default(), 0)));
    }
    let mut buf = Vec::new();
    let mut count = Count::default();
    if !write {
        let (_, len) = stream::<Vec<u8>>(&mut BufReader::new(src), &mut buf, edit, &mut count, None)?;
        return Ok(Some((count, len)));
    }
    let mut reader = BufReader::new(Seen { file: src, last: Vec::new(), total: 0 });
    let (prefix, first) = until_change(&mut reader, &mut buf, edit)?;
    let Some((n, first)) = first else { return Ok(Some((count, prefix))) };
    let tmp_path = tmp_of(path);
    let mut tmp = TmpFile(Some(tmp_path.clone()));
    let mut out = BufWriter::new(std::fs::File::create(&tmp_path)?);
    copy_prefix(&reader.get_ref().file, prefix, &mut out)?;
    let line = body(&buf).len();
    let kept = emit(first, &buf, line, &mut count, Some(&mut out))?;
    let (rest, more) = stream(&mut reader, &mut buf, edit, &mut count, Some(&mut out))?;
    let (read, len) = (prefix + n + rest, prefix + kept + more);
    let file = out.into_inner().map_err(std::io::IntoInnerError::into_error)?;
    file.set_permissions(meta.permissions())?;
    file.sync_all()?;
    drop(file);
    // A file replaced or moved meanwhile would be lost by the rename, and one cut shorter was rewritten
    // by someone: again. Lines appended to the same file are past what the reader read; `join_tail`
    // carries them after the rename, unless the last line read had no end and the writer finished it
    // since (its halves would be judged apart), or the file was written anew in place, which keeps its
    // inode and may leave it as long or longer: the bytes before the end read must still read the same.
    match std::fs::metadata(path) {
        Ok(m) if m.dev() == meta.dev() && m.ino() == meta.ino() && m.len() >= read && reader.get_ref().still(read, m.len() > read)? => {}
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => return Ok(None),
    }
    std::fs::rename(&tmp_path, path)?;
    tmp.0 = None;
    let more = join_tail(&mut reader, &mut buf, edit, &mut count, path)?;
    Ok(Some((count, len + more)))
}

/// Reads `r`'s lines through `edit` until the first it drops or changes: the bytes before that line,
/// and the line's length (it stays in `buf`) with its edit; None when every line stays.
fn until_change(r: &mut impl BufRead, buf: &mut Vec<u8>, edit: &mut impl FnMut(&[u8]) -> Edit) -> std::io::Result<(u64, Option<(u64, Edit)>)> {
    let mut read = 0u64;
    loop {
        buf.clear();
        let n = r.read_until(b'\n', buf)? as u64;
        if n == 0 {
            return Ok((read, None));
        }
        match edit(body(buf)) {
            Edit::Keep => read += n,
            e => return Ok((read, Some((n, e)))),
        }
    }
}

/// A rewrite's source file, keeping the last bytes read from it: between `follow::GUARD` and twice as
/// many, so the copy costs O(bytes read) in all.
struct Seen {
    file: std::fs::File,
    last: Vec<u8>,
    /// The bytes read from `file`.
    total: u64,
}

impl std::io::Read for Seen {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use crate::follow::GUARD;
        let n = std::io::Read::read(&mut self.file, buf)?;
        let got = &buf[..n];
        if got.len() >= GUARD {
            self.last.clear();
            self.last.extend_from_slice(&got[got.len() - GUARD..]);
        } else {
            let held = self.last.len() + got.len();
            if held > 2 * GUARD {
                self.last.drain(..held - GUARD);
            }
            self.last.extend_from_slice(got);
        }
        self.total += n as u64;
        Ok(n)
    }
}

impl Seen {
    /// Whether the file still holds, before offset `read`, the last `follow::GUARD` bytes this read
    /// there (fewer when it read fewer), and, if it `grew` past `read`, whether those end a line: one
    /// read at that offset, the reader's position left where it is. follow.rs `follow` trusts an
    /// extension the same way. False when the reads did not end at `read`, or the file is now shorter.
    fn still(&self, read: u64, grew: bool) -> std::io::Result<bool> {
        use std::os::unix::fs::FileExt;
        let seen = &self.last[self.last.len().saturating_sub(crate::follow::GUARD)..];
        if self.total != read || (grew && seen.last().is_some_and(|b| *b != b'\n')) {
            return Ok(false);
        }
        let mut now = vec![0u8; seen.len()];
        match self.file.read_exact_at(&mut now, read - seen.len() as u64) {
            Ok(()) => Ok(now == seen),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// The first `n` bytes of `src` to `out`, read at their offsets: the position of a reader over `src`
/// stays where it is.
fn copy_prefix(src: &std::fs::File, n: u64, out: &mut impl Write) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut chunk = vec![0u8; 64 * 1024];
    let mut at = 0u64;
    while at < n {
        let want = usize::try_from(n - at).map_or(chunk.len(), |left| left.min(chunk.len()));
        src.read_exact_at(&mut chunk[..want], at)?;
        out.write_all(&chunk[..want])?;
        at += want as u64;
    }
    Ok(())
}

/// After the rename: an unlocked append that landed after the length check, or through a handle opened
/// before the rename, went to the old file, which `r` still reads past what the pass read. Its lines,
/// through `edit`, are appended to the new file at `path`. Returns the bytes appended.
fn join_tail(r: &mut impl BufRead, buf: &mut Vec<u8>, edit: &mut impl FnMut(&[u8]) -> Edit, count: &mut Count, path: &Path) -> std::io::Result<u64> {
    let mut tail = Vec::new();
    let (_, more) = stream(r, buf, edit, count, Some(&mut tail))?;
    if !tail.is_empty() {
        let mut f = std::fs::OpenOptions::new().append(true).open(path)?;
        f.write_all(&tail)?;
        f.sync_all()?;
    }
    Ok(more)
}

/// The lines `r` has left, each without its end given to `edit`; what it keeps or puts goes to `out`.
/// Returns the bytes read and the bytes kept or put.
fn stream<W: Write>(
    r: &mut impl BufRead,
    buf: &mut Vec<u8>,
    edit: &mut impl FnMut(&[u8]) -> Edit,
    count: &mut Count,
    mut out: Option<&mut W>,
) -> std::io::Result<(u64, u64)> {
    let (mut read, mut len) = (0u64, 0u64);
    loop {
        buf.clear();
        let n = r.read_until(b'\n', buf)?;
        if n == 0 {
            return Ok((read, len));
        }
        read += n as u64;
        let line = body(buf).len();
        let e = edit(&buf[..line]);
        len += emit(e, buf, line, count, out.as_deref_mut())?;
    }
}

/// `e`, the edit of the line in `buf` (its body the first `line` bytes), counted and written to `out`:
/// the line as its bytes, nothing, or the new text with the line's own end. Returns the bytes kept or
/// put.
fn emit<W: Write>(e: Edit, buf: &[u8], line: usize, count: &mut Count, out: Option<&mut W>) -> std::io::Result<u64> {
    match e {
        Edit::Keep => {
            if let Some(w) = out {
                w.write_all(buf)?;
            }
            Ok(buf.len() as u64)
        }
        Edit::Drop => {
            count.removed += 1;
            Ok(0)
        }
        Edit::Put(s) => {
            count.changed += 1;
            let end = &buf[line..];
            if let Some(w) = out {
                w.write_all(s.as_bytes())?;
                w.write_all(end)?;
            }
            Ok((s.len() + end.len()) as u64)
        }
    }
}

// ---------------------------------------------------------------- what each line is

/// How a file's lines are judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Lessons: the line's `id` is an erased lesson.
    Lessons,
    /// Episodes, candidates and judged candidates: the line's `id` is an erased episode.
    Episodes,
    /// Constraints: the `lesson` it was ratified from, or its own id, is erased.
    Constraints,
    /// Reasoning excerpts: one of its `episodes` is erased.
    Reasoning,
    /// Cues: the line's `id` is an erased lesson.
    Cues,
    /// Outcomes: the text aligned with an erased lesson is cleared.
    Outcomes,
    /// Any line naming an erased id as a whole token (`names`).
    Named,
    /// A state file: `Named` per line, but a hook's marker of ids (`id_marker`) stays.
    State,
    /// A state file of an erased episode's session (`Sets::of_session`): `State`, and also each line
    /// that holds that episode's words (`Sets::words`), which its prompt lines carry without an id.
    Said,
    /// A session's presence record (presence.rs): its `prompt` is cleared when it is an erased episode's
    /// (`Sets::prompts`, or its words in that session).
    Presence,
    /// `Named`, or a question whose `decision_key` an erased queen lesson was written from
    /// (`Sets::decisions`); the ids of the questions it removes are erased in the statistics too.
    Queen,
    /// The `text` of an event cleared, the event staying, when it names an erased id (queen ids
    /// included), is an erased episode's own event (`OWN_EVENTS`, its session and ms), or a review
    /// finding's (its session and fix subject).
    Stats,
    /// Origin records of the removed synced lines.
    Origins,
    /// This module's leftover temporary file: deleted whole.
    Leftover,
}

/// One file the erase looks at.
#[derive(Debug, Clone)]
struct Target {
    path: PathBuf,
    rule: Rule,
    /// Its lock: held while the store's files are rewritten (`Held`), or taken for its rewrite alone,
    /// after those are let go, when its writers lock it (`Kept`: when `<file>.lock` exists; unlocked
    /// appends are caught by `pass`, module doc "Safety").
    lock: Lock,
    /// A synced log (or the quarantine of synced lines): its removed lines' hashes go into the record.
    synced: bool,
    /// For a copy of a file its writers lock (`Kept`), that file: a writer may hold the file's lock while
    /// it writes the copy (borg-mesh origin.rs `quarantine` writes `<log>.quarantine-tmp`, then renames
    /// it over the log), so the copy is rewritten under that lock. None for every other target.
    base: Option<PathBuf>,
}

impl Target {
    /// The file whose lock guards this target's rewrite: its `base`, or itself.
    fn lock_file(&self) -> &Path {
        self.base.as_deref().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lock {
    Held,
    Kept,
}

/// The lessons file and the files whose locks the erase holds throughout, in the order taken.
const HELD: [&str; 3] = ["lessons.jsonl", "episodes.jsonl", learn::candidates::FILE];

/// Whether `name` is a lock file (`<file>.lock`, live.rs `locked`).
fn is_lock(name: &Path) -> bool {
    name.extension().is_some_and(|x| x == "lock")
}

/// Whether `path` is a temporary file of a rewrite (`TMP`).
fn is_tmp(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.as_encoded_bytes().ends_with(TMP.as_bytes()))
}

/// The store's files the erase rewrites, each file's copies beside it after it, the state files and the
/// statistics last but one, and the origin records last. A rewrite's leftover temporary file beside any
/// of them is deleted (`Rule::Leftover`).
fn targets(home: &Path) -> Vec<Target> {
    use Lock::{Held, Kept};
    let top: [(&str, Rule, Lock, bool); 9] = [
        ("lessons.jsonl", Rule::Lessons, Held, true),
        (crate::reach::PERSONAL_FILE, Rule::Lessons, Held, false),
        ("episodes.jsonl", Rule::Episodes, Held, false),
        (learn::candidates::FILE, Rule::Episodes, Held, false),
        (learn::candidates::JUDGED_FILE, Rule::Episodes, Held, false),
        (crate::veto::FILE, Rule::Constraints, Kept, true),
        ("reasoning.jsonl", Rule::Reasoning, Kept, true),
        ("cues.jsonl", Rule::Cues, Kept, false),
        ("outcomes.jsonl", Rule::Outcomes, Kept, false),
    ];
    let names: Vec<String> = std::fs::read_dir(home)
        .map(|d| d.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (name, rule, lock, synced) in top {
        let base = home.join(name);
        out.push(Target { path: base.clone(), rule, lock, synced, base: None });
        let prefix = format!("{name}.");
        let mut copies: Vec<&String> = names.iter().filter(|n| n.starts_with(&prefix) && !is_lock(Path::new(n))).collect();
        copies.sort();
        for c in copies {
            let path = home.join(c);
            let (rule, of) = if is_tmp(&path) { (Rule::Leftover, None) } else { (rule, (lock == Kept).then(|| base.clone())) };
            out.push(Target { path, rule, lock: Kept, synced: false, base: of });
        }
    }
    let mesh = crate::mesh::dir(home);
    let stats = home.join("stats");
    for (path, rule, synced) in [
        (home.join("queen").join("queue.jsonl"), Rule::Queen, false),
        (home.join("steer").join("inbox.jsonl"), Rule::Named, false),
        (mesh.join("quarantine.jsonl"), Rule::Named, true),
        (mesh.join("directives.jsonl"), Rule::Named, false),
    ] {
        leftover(&mut out, &path);
        out.push(Target { path, rule, lock: Kept, synced, base: None });
    }
    for dir in state_dirs(home) {
        out.extend(files_in(&dir).into_iter().filter(|p| !ids_only(p)).map(|path| {
            let rule = if is_tmp(&path) { Rule::Leftover } else { Rule::State };
            Target { path, rule, lock: Kept, synced: false, base: None }
        }));
    }
    // presence.rs's own temporary files (`.<session>.<pid>.tmp`) are a write in flight: left to it.
    let presence = files_in(&crate::presence::dir(home)).into_iter().filter(|p| p.extension().is_some_and(|x| x == "json"));
    out.extend(presence.map(|path| Target { path, rule: Rule::Presence, lock: Kept, synced: false, base: None }));
    for name in ["events.jsonl", "backfill.jsonl"] {
        let path = stats.join(name);
        leftover(&mut out, &path);
        out.push(Target { path, rule: Rule::Stats, lock: Kept, synced: false, base: None });
    }
    let origins = crate::mesh::origins_path(home);
    leftover(&mut out, &origins);
    out.push(Target { path: origins, rule: Rule::Origins, lock: Kept, synced: false, base: None });
    out
}

/// The files of `dir` but its lock files, sorted; none when it cannot be read.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        d.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).filter(|p| !is_lock(p)).collect();
    files.sort();
    files
}

/// State files of ids and counts alone, by what follows the session in their name: a session's queue
/// (hook.rs `queued_file`: `<ids> @<check>`, `placebo`, `instead-next`, `live`, `live-next` lines) and
/// its cost lines (hook.rs `cost`: `judge call=... returned=<ids>`, which `prefilter.rs` and
/// `judge_length.rs` count). An erased id is opaque there, as in the outcomes, and the other lessons keep their queue.
const ID_FILES: [&str; 2] = ["queued", "cost"];

/// Whether the state file `path` is one of `ID_FILES` (or a file of theirs, `<session>.queued.wake`).
fn ids_only(path: &Path) -> bool {
    let kind = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split_once('.')).map_or("", |(_, k)| k);
    ID_FILES.iter().any(|f| kind.strip_prefix(f).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
}

/// The leftover temporary file of a rewrite of `path`, when there is one, as a target.
fn leftover(out: &mut Vec<Target>, path: &Path) {
    let tmp = tmp_of(path);
    if tmp.is_file() {
        out.push(Target { path: tmp, rule: Rule::Leftover, lock: Lock::Kept, synced: false, base: None });
    }
}

/// The state directories of the store `home`: its own `state/`, and `BORG_STATE` when set (as learn.rs
/// `ctx_path` and the hooks resolve it).
fn state_dirs(home: &Path) -> Vec<PathBuf> {
    let mut out = vec![home.join("state")];
    if let Some(s) = std::env::var_os("BORG_STATE").filter(|s| !s.is_empty()).map(PathBuf::from)
        && !out.contains(&s)
    {
        out.push(s);
    }
    out
}

/// A byte an id may hold: what lesson, episode and queen ids are made of.
fn id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'#' | b'.')
}

/// Whether `line` names an id `has` knows as a whole token: a run of id bytes, never a part of a longer
/// id (`L1` is not named by `L12`). A token also counts without the JSON escape glued to its front (the
/// `n` of `\nL1`, the `uXXXX` of a `\u` escape) and without a sentence's trailing full stop. O(bytes)
/// with a set lookup per token.
fn names(line: &[u8], has: &impl Fn(&str) -> bool) -> bool {
    let mut i = 0;
    while i < line.len() {
        if !id_byte(line[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < line.len() && id_byte(line[i]) {
            i += 1;
        }
        let tok = &line[start..i];
        let unescaped = match (start.checked_sub(1).map(|p| line[p]), tok.first()) {
            (Some(b'\\'), Some(b'u')) => tok.get(5..),
            (Some(b'\\'), Some(b'n' | b't' | b'r' | b'b' | b'f')) => tok.get(1..),
            _ => None,
        };
        for t in std::iter::once(tok).chain(unescaped) {
            let Ok(t) = std::str::from_utf8(t) else { continue };
            let trimmed = t.trim_end_matches('.');
            if has(t) || (trimmed.len() < t.len() && has(trimmed)) {
                return true;
            }
        }
    }
    false
}

#[derive(Deserialize)]
struct IdOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
}

/// A queen question (queen.rs `Entry`) as the `Queen` rule reads it.
#[derive(Deserialize)]
struct QuestionOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    decision_key: Option<Text<'a>>,
}

/// A constraint (veto.rs `ratify`) as the erase reads it: its own id, under which conscience.rs
/// `constraints` delivers it, and the lesson it was ratified from.
#[derive(Deserialize)]
struct ConstraintOf<'a> {
    #[serde(default, borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    lesson: Cow<'a, str>,
}

impl ConstraintOf<'_> {
    /// Whether it is erased: its lesson or its own id, trimmed, as conscience.rs `constraints` reads them.
    fn erased(&self, lessons: &HashSet<String>) -> bool {
        lessons.contains(self.lesson.trim()) || lessons.contains(self.id.trim())
    }
}

#[derive(Deserialize)]
struct NoteOf<'a> {
    #[serde(default, borrow)]
    episodes: Vec<Text<'a>>,
    #[serde(default, borrow)]
    repo: Cow<'a, str>,
    #[serde(default, borrow)]
    commit: Cow<'a, str>,
}

/// A presence record as the `Presence` rule reads it.
#[derive(Deserialize)]
struct PresenceOf<'a> {
    #[serde(borrow)]
    session: Text<'a>,
    #[serde(default, borrow)]
    prompt: Option<Text<'a>>,
}

/// A statistics event as the `Stats` rule reads it: its text raw, decoded only for a review finding.
#[derive(Deserialize)]
struct EventOf<'a> {
    #[serde(default, borrow)]
    kind: Option<Text<'a>>,
    #[serde(default, borrow)]
    session: Option<Text<'a>>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    text: Option<&'a RawValue>,
}

impl EventOf<'_> {
    /// Whether it carries text: a non-empty `text`.
    fn has_text(&self) -> bool {
        self.text.is_some_and(|t| !matches!(t.get(), "\"\"" | "null"))
    }
}

/// The statistics events an episode's own capture writes, at its session and ms: learn.rs
/// `count_correction`, veto.rs `record` and assimilate.rs `count_veto`, and learn.rs's repeated veto.
const OWN_EVENTS: [&str; 3] = [crate::stats::CORRECTION, crate::stats::VETO, crate::stats::VETO_REPEAT];

/// The id prefix of a lesson a queen answer wrote, before its question's decision key (queen.rs `lesson`).
const QUEEN_LESSON: &str = "queen-";

/// The hooks' state markers that carry text (hook.rs): the agent's answer (`#borg-answer`), its work
/// (`WORK`) and a proposal (`PROPOSAL`). Every other `#borg-` marker lists ids with numbers, a policy's
/// name and a check's hex, never text; one naming an erased id stays (`id_marker`).
const TEXT_MARKERS: [&str; 3] = ["#borg-answer", "#borg-work", "#borg-proposal"];

/// Whether the state line `line` is a hook's marker of ids (`TEXT_MARKERS`): the other lessons on it
/// keep their asks, propensities, verdicts and checks, and the erased id is opaque there as in the
/// outcomes. A marker added later counts as one of ids unless it joins `TEXT_MARKERS`; the test
/// `every_state_marker_is_known` makes its author choose.
fn id_marker(line: &[u8]) -> bool {
    line.starts_with(b"#borg-") && !TEXT_MARKERS.iter().any(|m| line.strip_prefix(m.as_bytes()).is_some_and(|rest| rest.first().is_none_or(|b| *b == b' ')))
}

#[derive(Deserialize)]
struct OutcomeOf<'a> {
    #[serde(default, borrow)]
    lessons: Vec<Text<'a>>,
    #[serde(default)]
    reasons: Option<IgnoredAny>,
    #[serde(default)]
    whys: Option<IgnoredAny>,
}

/// The outcome `line` with its `reasons` and `whys` entries cleared where they align with an erased
/// lesson (`Put`); `Keep` when it holds none of those (the line stays as its bytes). A line that does
/// not parse, or whose `reasons` or `whys` is no array of strings, no reader counts: it goes (`Drop`).
fn cleared(line: &str, lessons: &HashSet<String>) -> Edit {
    let Ok(o) = serde_json::from_str::<OutcomeOf>(line) else { return Edit::Drop };
    if o.reasons.is_none() && o.whys.is_none() {
        return Edit::Keep;
    }
    let at: Vec<usize> = o.lessons.iter().enumerate().filter(|(_, l)| lessons.contains(&***l)).map(|(i, _)| i).collect();
    if at.is_empty() {
        return Edit::Keep;
    }
    let mut unreadable = false;
    let new = with_members(line, |k, v| {
        if !matches!(k, "reasons" | "whys") {
            return None;
        }
        blank(v, &at).unwrap_or_else(|_| {
            unreadable = true;
            None
        })
    });
    match new {
        Some(s) => Edit::Put(s),
        None if unreadable => Edit::Drop,
        None => Edit::Keep,
    }
}

/// The JSON object `line` with the members `new` gives a value for (raw JSON) set to it, every other
/// member keeping its bytes, fields this binary does not know included; None when `new` gave none, and
/// then nothing is built.
fn with_members(line: &str, mut new: impl FnMut(&str, &str) -> Option<String>) -> Option<String> {
    let members: crate::jsonl::Members = serde_json::from_str(line).ok()?;
    let changes: Vec<(usize, String)> = members.0.iter().enumerate().filter_map(|(i, (k, v))| new(k, v.get()).map(|t| (i, t))).collect();
    if changes.is_empty() {
        return None;
    }
    let mut changes = changes.into_iter().peekable();
    let mut out = Vec::with_capacity(line.len());
    out.push(b'{');
    for (n, (k, v)) in members.0.iter().enumerate() {
        if n > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, &**k).ok()?;
        out.push(b':');
        match changes.next_if(|(i, _)| *i == n) {
            Some((_, text)) => out.extend_from_slice(text.as_bytes()),
            None => out.extend_from_slice(v.get().as_bytes()),
        }
    }
    out.push(b'}');
    String::from_utf8(out).ok()
}

/// The JSON string array `raw` with the non-empty strings at `at` made empty; None when none was.
///
/// # Errors
/// `raw` is no array of strings (or nulls).
fn blank(raw: &str, at: &[usize]) -> serde_json::Result<Option<String>> {
    let mut items: Vec<Option<Text>> = serde_json::from_str(raw)?;
    let mut any = false;
    for &i in at {
        if let Some(Some(t)) = items.get_mut(i)
            && !t.is_empty()
        {
            *t = Text(Cow::Borrowed(""));
            any = true;
        }
    }
    if !any {
        return Ok(None);
    }
    let plain: Vec<Option<&str>> = items.iter().map(|t| t.as_deref()).collect();
    serde_json::to_string(&plain).map(Some)
}

/// The ids and keys a pass judges lines by.
#[derive(Debug, Default, Clone)]
struct Sets {
    lessons: HashSet<String>,
    episodes: HashSet<String>,
    /// The queen questions the queue pass removed (their events go from the statistics too).
    queen: HashSet<String>,
    /// The decision keys of the erased lessons a queen answer wrote (`queen-<key>`, queen.rs `lesson`):
    /// the queue lines of that question, asked and answered, name the key and their own `q` id, never
    /// the lesson's.
    decisions: HashSet<String>,
    /// [`event_key`] of each erased episode: its own statistics events' session and ms.
    events: FxSet<u64>,
    /// [`own_key`] of each erased episode's own statistics events: their session, ms and text.
    own: FxSet<u64>,
    /// [`subject_key`] of each erased review finding: its statistics event's session and text.
    subjects: FxSet<u64>,
    /// [`finder_key`] of each erased review finding: its statistics event's session.
    finders: FxSet<u64>,
    /// The synced-log lines an erase stopped midway removed already, by hash (their origins go too).
    hashes: FxSet<[u8; 32]>,
    /// The erased episodes' sessions as state file names (notes.rs `safe`).
    sessions: HashSet<String>,
    /// The erased episodes' words, task and agent text, line by line (`needles`), as one matcher.
    words: Option<regex::bytes::Regex>,
    /// [`prompt_key`] of each erased episode's words: what presence.rs shows of its prompt.
    prompts: FxSet<u64>,
}

impl Sets {
    fn named(&self, line: &[u8]) -> bool {
        names(line, &|t: &str| self.lessons.contains(t) || self.episodes.contains(t) || self.queen.contains(t))
    }

    /// Whether the state file `path` is of an erased episode's session (its name before the first `.`),
    /// whose lines may hold its words without an id (`Rule::Said`).
    fn of_session(&self, path: &Path) -> bool {
        let stem = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('.').next()).unwrap_or_default();
        self.words.is_some() && self.sessions.contains(stem)
    }

    /// Whether the presence record `p` shows an erased episode's prompt: the first line presence.rs
    /// keeps of it, or its words, in that episode's session.
    fn erased_prompt(&self, p: &PresenceOf) -> bool {
        let (session, prompt) = (crate::presence::safe(&p.session), or_empty(p.prompt.as_ref()));
        !prompt.is_empty()
            && (self.prompts.contains(&prompt_key(&session, prompt))
                || (self.sessions.contains(&session) && self.words.as_ref().is_some_and(|w| w.is_match(prompt.as_bytes()))))
    }

    /// Whether the statistics event `e` is an erased episode's own (`OWN_EVENTS`) or an erased review
    /// finding's.
    fn own_event(&self, e: &EventOf) -> bool {
        let (Some(kind), Some(session)) = (&e.kind, &e.session) else { return false };
        let text = || e.text.and_then(|t| serde_json::from_str::<Text>(t.get()).ok());
        if OWN_EVENTS.contains(&&**kind) {
            return self.events.contains(&event_key(session, e.ms)) && text().is_some_and(|t| self.own.contains(&own_key(session, e.ms, learn::words_key(&t))));
        }
        &**kind == crate::stats::REVIEW_FINDING
            && self.finders.contains(&finder_key(session))
            && text().is_some_and(|t| self.subjects.contains(&subject_key(session, &t)))
    }
}

/// Guard: the shortest line of an episode's task, agent text or regret that marks a state line as holding
/// it. A shorter line ("ok", "yes") of those is no sign of that episode.
const NEEDLE_BYTES: usize = 12;
/// Guard: the shortest line of the engineer's own words that marks a state line as holding them. Only
/// the erased episode's own session's files are searched, and learn.rs `rejection` captures more than 3
/// bytes.
const SAID_BYTES: usize = 4;

/// The lines of `text` a state file would hold verbatim (each trimmed, at least `min` bytes), and each
/// as a JSON string body where escaping changes it.
fn needles(text: &str, min: usize, out: &mut BTreeSet<String>) {
    for l in text.lines().map(str::trim).filter(|l| l.len() >= min) {
        out.insert(l.to_string());
        if let Ok(j) = serde_json::to_string(l)
            && j.len() != l.len() + 2
        {
            out.insert(j[1..j.len() - 1].to_string());
        }
    }
}

/// One matcher for all of `needles`, found anywhere in a file's bytes: an alternation of literals, which
/// the regex crate searches in one pass (O(bytes)). None without needles.
fn matcher(needles: &BTreeSet<String>) -> Option<regex::bytes::Regex> {
    if needles.is_empty() {
        return None;
    }
    let alt: Vec<String> = needles.iter().map(|n| regex::escape(n)).collect();
    // Too many to compile: every line of the sessions' state files counts as holding them.
    regex::bytes::RegexBuilder::new(&alt.join("|")).size_limit(1 << 26).build().ok().or_else(|| regex::bytes::Regex::new("").ok())
}

/// What a pass found besides its counts.
#[derive(Debug, Default)]
struct Found {
    hashes: FxSet<[u8; 32]>,
    queen: HashSet<String>,
    /// Git notes of the removed reasoning excerpts: (repo, commit).
    notes: BTreeSet<(String, String)>,
}

/// What `rule` does with `line`; the synced lines it removes are hashed into `found`. A line whose
/// projection does not parse (torn by a crash or a full disk, or not UTF-8), which every reader skips,
/// goes when it names an erased id as a whole token: it holds nothing a reader counts, and may hold the
/// text.
fn judge(rule: Rule, line: &[u8], sets: &Sets, synced: bool, found: &mut Found) -> Edit {
    fn parsed<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Option<T> {
        std::str::from_utf8(line).ok().and_then(|t| serde_json::from_str(t).ok())
    }
    let text = || std::str::from_utf8(line).ok();
    let unreadable = || sets.named(line);
    let gone = match rule {
        Rule::Lessons | Rule::Cues => parsed::<IdOf>(line).map_or_else(unreadable, |l| sets.lessons.contains(&*l.id)),
        Rule::Episodes => parsed::<IdOf>(line).map_or_else(unreadable, |e| sets.episodes.contains(&*e.id)),
        Rule::Constraints => parsed::<ConstraintOf>(line).map_or_else(unreadable, |c| c.erased(&sets.lessons)),
        // An erased episode in `episodes` is a whole id token: a line naming none stays unparsed.
        Rule::Reasoning if !sets.named(line) => false,
        Rule::Reasoning => match parsed::<NoteOf>(line) {
            Some(n) if n.episodes.iter().any(|e| sets.episodes.contains(&**e)) => {
                if !n.commit.is_empty() {
                    found.notes.insert((n.repo.into_owned(), n.commit.into_owned()));
                }
                true
            }
            Some(_) => false,
            None => unreadable(),
        },
        Rule::Outcomes => {
            // Only a line that names an erased lesson is parsed; one that does not parse goes.
            if !names(line, &|t: &str| sets.lessons.contains(t)) {
                return Edit::Keep;
            }
            return text().map_or(Edit::Drop, |t| cleared(t, &sets.lessons));
        }
        Rule::Named => sets.named(line),
        Rule::State => sets.named(line) && !id_marker(line),
        Rule::Said => !id_marker(line) && (sets.named(line) || sets.words.as_ref().is_some_and(|w| w.is_match(line))),
        // No erased episode's prompt to clear (`Sets::erased_prompt` is false for every record): only a
        // line naming an erased id is parsed, to see whether it is unreadable.
        Rule::Presence if sets.prompts.is_empty() && (sets.sessions.is_empty() || sets.words.is_none()) && !sets.named(line) => false,
        Rule::Presence => {
            let Some(p) = parsed::<PresenceOf>(line) else { return if unreadable() { Edit::Drop } else { Edit::Keep } };
            if !sets.erased_prompt(&p) {
                return Edit::Keep;
            }
            // Should the line not be rewritable, it goes whole: its prompt must.
            return text().and_then(|t| with_members(t, |k, _| (k == "prompt").then(|| "\"\"".to_string()))).map_or(Edit::Drop, Edit::Put);
        }
        Rule::Queen => {
            // The queue is parsed per line only when a queen lesson is erased.
            let named = sets.named(line);
            let q = (named || !sets.decisions.is_empty()).then(|| text().and_then(|t| serde_json::from_str::<QuestionOf>(t).ok())).flatten();
            let gone = named || q.as_ref().and_then(|q| q.decision_key.as_deref()).is_some_and(|k| sets.decisions.contains(k));
            if gone && let Some(q) = q {
                found.queen.insert(q.id.into_owned());
            }
            gone
        }
        // Only an event's text: the event stays with its kind, ids and counts, as an outcome line does,
        // so the published rollups (stats.rs `rollup`, which never folds the text) keep their counts.
        Rule::Stats => {
            let named = sets.named(line);
            if !named && sets.events.is_empty() && sets.subjects.is_empty() {
                return Edit::Keep;
            }
            // An event that names an erased id but does not parse is counted by no rollup: it goes.
            let Some(t) = text() else { return if named { Edit::Drop } else { Edit::Keep } };
            let gone = match serde_json::from_str::<EventOf>(t) {
                Ok(e) => e.has_text() && (named || sets.own_event(&e)),
                Err(_) => return if named { Edit::Drop } else { Edit::Keep },
            };
            if !gone {
                return Edit::Keep;
            }
            // Should the line not be rewritable, it goes whole: its text must.
            return with_members(t, |k, _| (k == "text").then(|| "\"\"".to_string())).map_or(Edit::Drop, Edit::Put);
        }
        Rule::Origins => {
            text().and_then(crate::mesh::OriginRef::parse).and_then(|o| o.hash()).is_some_and(|h| sets.hashes.contains(&h) || found.hashes.contains(&h))
        }
        Rule::Leftover => true,
    };
    if !gone {
        return Edit::Keep;
    }
    if synced && let Ok(t) = std::str::from_utf8(line) {
        found.hashes.insert(crate::mesh::line_hash(t));
    }
    Edit::Drop
}

// ---------------------------------------------------------------- the plan

/// The lessons' episode lists of the store: lesson → episodes, episode → lessons, over every version
/// of every lessons file and its copies.
#[derive(Debug, Default)]
struct Graph {
    episodes_of: HashMap<String, HashSet<String>>,
    lessons_of: HashMap<String, HashSet<String>>,
    /// How many lines each lesson has (its versions), for the dry run.
    lines: HashMap<String, usize>,
    /// The lessons with a tombstone `borg move` left (reach.rs `MOVED`): their text lives on in the
    /// collective they were moved to.
    moved: HashSet<String>,
}

#[derive(Deserialize)]
struct LinksOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    episodes: Vec<Text<'a>>,
    /// Raw, so a question is never decoded: only a move's tombstone is looked for.
    #[serde(default, borrow)]
    question: Option<&'a RawValue>,
}

/// A line of moves.rs `PLACED_FILE`: a lesson `borg move` placed in this store, and where from.
#[derive(Deserialize)]
struct PlacedOf<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(default, borrow)]
    from: Option<Cow<'a, str>>,
}

/// Each line of `path` that reads as UTF-8 text, without its end, through one reused buffer.
pub(crate) fn each_line(path: &Path, mut f: impl FnMut(&str)) {
    let Ok(file) = std::fs::File::open(path) else { return };
    let mut r = BufReader::new(file);
    let mut buf = Vec::new();
    while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
        if let Ok(line) = std::str::from_utf8(body(&buf)) {
            f(line);
        }
        buf.clear();
    }
}

fn graph(targets: &[Target]) -> Graph {
    let mut g = Graph::default();
    for t in targets.iter().filter(|t| t.rule == Rule::Lessons) {
        each_line(&t.path, |line| {
            let Ok(l) = serde_json::from_str::<LinksOf>(line) else { return };
            *crate::jsonl::slot(&mut g.lines, &l.id, || 0) += 1;
            if l.question.is_some_and(|q| q.get().strip_prefix('"').and_then(|q| q.strip_suffix('"')) == Some(crate::reach::MOVED)) && !g.moved.contains(&*l.id)
            {
                g.moved.insert(l.id.to_string());
            }
            let eps = crate::jsonl::slot(&mut g.episodes_of, &l.id, HashSet::new);
            for e in &l.episodes {
                if !eps.contains(&**e) {
                    eps.insert(e.to_string());
                }
            }
            for e in &l.episodes {
                let ls = crate::jsonl::slot(&mut g.lessons_of, e, HashSet::new);
                if !ls.contains(&*l.id) {
                    ls.insert(l.id.to_string());
                }
            }
        });
    }
    g
}

/// An erased episode's line as the plan reads it, once its id (`IdOf`) is known to be erased.
#[derive(Deserialize)]
struct SaidOf<'a> {
    #[serde(default, borrow)]
    session: Option<Text<'a>>,
    #[serde(default)]
    ms: i64,
    #[serde(default, borrow)]
    kind: Option<Text<'a>>,
    #[serde(default, borrow)]
    via: Option<Text<'a>>,
    #[serde(default, borrow)]
    rejected_tool: Option<Text<'a>>,
    #[serde(default, borrow)]
    correction: Option<Text<'a>>,
    #[serde(default, borrow)]
    task: Option<Text<'a>>,
    #[serde(default, borrow)]
    agent: Option<Text<'a>>,
    #[serde(default, borrow)]
    regret: Option<RegretOf<'a>>,
    /// A judged candidate's words key (learn/candidates.rs `Judged::w`).
    #[serde(default)]
    w: Option<u64>,
}

#[derive(Deserialize)]
struct RegretOf<'a> {
    #[serde(default, borrow)]
    fix_subject: Option<Text<'a>>,
}

/// The text of an optional field, empty when absent.
fn or_empty<'a>(t: Option<&'a Text>) -> &'a str {
    t.map_or("", |t| t)
}

/// Why a file is deleted whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// Derived, rebuilt from the logs.
    Cache,
    /// A temporary file of an erase that stopped.
    Leftover,
    /// A reach plan naming an erased lesson.
    ReachPlan,
}

impl std::fmt::Display for Deleted {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Deleted::Cache => "derived, rebuilt from the logs",
            Deleted::Leftover => "a temporary file of an erase that stopped",
            Deleted::ReachPlan => "a reach plan naming an erased lesson",
        })
    }
}

/// What an erase would do (`plan`) or did (`apply`).
#[derive(Debug, Default, Clone)]
pub struct Plan {
    pub home: PathBuf,
    /// The lessons erased, with how many lines (versions) of each the lessons files hold.
    pub lessons: BTreeMap<String, usize>,
    /// The constraints erased: those ratified from an erased lesson, and those asked for by their own id
    /// (`ratified`). The record lists them among the lessons.
    pub constraints: BTreeSet<String>,
    /// The episodes erased, with their keys.
    pub episodes: BTreeMap<String, Gone>,
    /// The ids asked for that name no lesson or episode here, and none erased before.
    pub unknown: Vec<String>,
    /// Each file rewritten: its path and the lines it loses or has cleared.
    pub files: Vec<(PathBuf, Count)>,
    /// Files deleted whole, and why.
    pub deleted: Vec<(PathBuf, Deleted)>,
    /// The vector index holds an erased lesson: dropped, and rebuilt from the remaining lessons.
    pub vectors: bool,
    /// The synced-log lines removed.
    pub hashes: BTreeSet<[u8; 32]>,
    /// The outcome log's length after its rewrite, when it changes.
    pub at: Option<u64>,
    /// What borg cannot reach, one line each.
    pub out_of_reach: Vec<String>,
    /// Every id reached was erased before.
    pub done_before: bool,
    /// An erase pending in this file cannot be read: `--apply` refuses until it is dealt with.
    pub blocked: Option<PathBuf>,
    /// A file the dry run could not read, with its error: the plan stopped there, and `--apply` would too.
    pub error: Option<String>,
    /// An erase stopped midway, which this one finishes: its record.
    pending: Option<Record>,
}

impl Plan {
    /// Whether applying it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.deleted.is_empty() && !self.vectors && self.pending.is_none() && self.done_before
    }

    fn shown(&self, p: &Path) -> String {
        p.strip_prefix(&self.home).map_or_else(|_| p.display().to_string(), |r| r.display().to_string())
    }

    /// What the erase changes, one line each.
    #[must_use]
    pub fn describe(&self, collective: &str) -> Vec<String> {
        let mut out = vec![format!("forget in collective {collective} ({})", self.home.display())];
        if let Some(p) = &self.blocked {
            out.push(format!("  {}", unreadable(p)));
            return out;
        }
        if let Some(e) = &self.error {
            out.push(format!("  cannot plan the erase: {e}; nothing was changed"));
            return out;
        }
        if !self.unknown.is_empty() {
            out.push(format!("  not found: {} (no lesson or episode of this collective, and none erased here before)", self.unknown.join(", ")));
            return out;
        }
        if self.is_empty() {
            out.push("  nothing left to erase: erased before, and nothing of it is left here".into());
            return out;
        }
        let lessons: Vec<String> = self.lessons.iter().map(|(id, n)| if *n > 1 { format!("{id} ({n} lines)") } else { id.clone() }).collect();
        out.push(format!("  lessons: {}", if lessons.is_empty() { "none".into() } else { lessons.join(", ") }));
        if !self.constraints.is_empty() {
            let ids: Vec<&str> = self.constraints.iter().map(String::as_str).collect();
            out.push(format!("  constraints (ratified from these lessons, or asked for by their own id): {}", ids.join(", ")));
        }
        let episodes: Vec<&str> = self.episodes.keys().map(String::as_str).collect();
        out.push(format!("  episodes: {}", if episodes.is_empty() { "none".into() } else { episodes.join(", ") }));
        for (p, c) in &self.files {
            let what = match (c.removed, c.changed) {
                (r, 0) => format!("remove {r} line(s)"),
                (0, ch) => format!("clear the text of {ch} line(s); their ids and counts stay"),
                (r, ch) => format!("remove {r} line(s), clear the text of {ch}"),
            };
            out.push(format!("  {}: {what}", self.shown(p)));
        }
        for (p, why) in &self.deleted {
            out.push(format!("  {}: delete ({why})", self.shown(p)));
        }
        if self.vectors {
            out.push("  vectors/: drop the index; rebuilt from the remaining lessons".into());
        }
        out.push(format!("  {FILE}: append one record: the ids, the episodes' keys and {} line hash(es), no text", self.hash_count()));
        if self.pending.is_some() {
            out.push(format!("  {PENDING}: an erase stopped midway; this one finishes it"));
        }
        if !self.out_of_reach.is_empty() {
            out.push("out of borg's reach (this erase does not change them):".into());
            out.extend(self.out_of_reach.iter().map(|l| format!("  {l}")));
        }
        out
    }

    /// How many line hashes the record holds: this erase's, and an interrupted one's not among them.
    fn hash_count(&self) -> usize {
        let earlier = self.pending.iter().flat_map(|p| &p.hashes).filter(|h| crate::mesh::lower_hex::<32>(h).is_none_or(|b| !self.hashes.contains(&b)));
        self.hashes.len() + earlier.count()
    }

    /// The record of this erase at `ms` by `by`; an interrupted erase's identity and hashes merged in.
    fn record(&self, ms: i64, by: &str) -> Record {
        let mut hashes: BTreeSet<String> = self.hashes.iter().map(|h| blake3::Hash::from_bytes(*h).to_hex().to_string()).collect();
        let (ms, by) = match &self.pending {
            Some(p) => {
                hashes.extend(p.hashes.iter().cloned());
                (p.ms, p.by.clone())
            }
            None => (ms, by.to_string()),
        };
        Record {
            kind: KIND,
            ms,
            by,
            lessons: self.lessons.keys().chain(&self.constraints).collect::<BTreeSet<_>>().into_iter().cloned().collect(),
            episodes: self.episodes.values().cloned().collect(),
            hashes: hashes.into_iter().collect(),
            at: self.at,
        }
    }

    /// The git notes of the removed reasoning excerpts, as out of reach.
    fn notes(&mut self, notes: &BTreeSet<(String, String)>) {
        for (repo, commit) in notes {
            let short: String = commit.chars().take(12).collect();
            let drop_it = format!("git notes --ref={} remove {commit}", crate::notes::NOTES_REF);
            self.out_of_reach.push(format!(
                "git note on {short} in {repo}: borg leaves git notes alone; `{drop_it}` there drops it, \
                 but the notes ref's history and any remote it was pushed to keep it"
            ));
        }
    }
}

/// The state of [`PENDING`] in a store.
#[derive(Debug)]
enum Pending {
    /// None there.
    None,
    /// An erase that finished: `erased.jsonl` holds its record.
    Recorded,
    /// One that cannot be read: what it reached is unknown.
    Unreadable,
    /// An erase stopped midway: its record.
    Open(Record),
}

/// The erase stopped midway in `home`, if any (`Pending`).
fn pending(home: &Path) -> Pending {
    let text = match std::fs::read_to_string(home.join(PENDING)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Pending::None,
        Err(_) => return Pending::Unreadable,
    };
    let Some(r) = parse(text.trim_end()) else { return Pending::Unreadable };
    if recorded(home, r.ms, &r.by) {
        return Pending::Recorded;
    }
    Pending::Open(Record {
        kind: KIND,
        ms: r.ms,
        by: r.by.to_string(),
        lessons: r.lessons.iter().map(|l| l.to_string()).collect(),
        episodes: r.episodes.iter().map(GoneRef::owned).collect(),
        hashes: r.hashes.iter().map(|h| h.to_string()).collect(),
        at: r.at,
    })
}

/// Whether `erased.jsonl` of `home` holds the record of the erase at `ms` by `by` (an erase that stopped
/// after appending it, before removing `PENDING`).
fn recorded(home: &Path, ms: i64, by: &str) -> bool {
    let mut found = false;
    each_line(&home.join(FILE), |line| found |= guard(line).is_some_and(|r| r.ms == ms && r.by == by));
    found
}

/// Plans erasing `ids` (lesson or episode ids) from the store `home`, changing nothing (module doc).
#[must_use]
pub fn plan(home: &Path, ids: &[&str]) -> Plan {
    dry(home, ids, &targets(home))
}

/// `plan` over `targets`. A file that cannot be read ends the plan there, with its error
/// (`Plan::error`); `--apply` stops at it too.
fn dry(home: &Path, ids: &[&str], targets: &[Target]) -> Plan {
    let mut e = prepare(home, ids, targets);
    if e.plan.blocked.is_some() || !e.plan.unknown.is_empty() {
        return e.plan;
    }
    if let Err(err) = e.dry_run(targets) {
        e.plan.error = Some(err.to_string());
    }
    e.plan
}

/// The erased episodes' keys from their lines, their own statistics events' keys, and the lines of their
/// text a state file would hold (`needles`). A line is parsed whole only when its id is erased.
#[derive(Default)]
struct Keys {
    gone: BTreeMap<String, Gone>,
    said: BTreeSet<String>,
    subjects: FxSet<u64>,
    finders: FxSet<u64>,
    prompts: FxSet<u64>,
    /// [`own_key`] of the text their own statistics events carry: the excerpt of the correction, and
    /// `<tool>: <excerpt>` for a rejected tool call (learn.rs `count_correction`, veto.rs `record`).
    own: FxSet<u64>,
}

fn keys(targets: &[Target], episodes: &HashSet<String>) -> Keys {
    let mut k = Keys::default();
    if episodes.is_empty() {
        return k;
    }
    for t in targets.iter().filter(|t| t.rule == Rule::Episodes) {
        each_line(&t.path, |line| {
            let Ok(id) = serde_json::from_str::<IdOf>(line) else { return };
            if !episodes.contains(&*id.id) {
                return;
            }
            let Ok(s) = serde_json::from_str::<SaidOf>(line) else { return };
            let (session, correction) = (or_empty(s.session.as_ref()), or_empty(s.correction.as_ref()));
            let is_regret = or_empty(s.kind.as_ref()) == learn::regret::KIND;
            needles(correction, if is_regret { NEEDLE_BYTES } else { SAID_BYTES }, &mut k.said);
            let snippet = crate::stats::excerpt(correction, crate::stats::FEED_CHARS);
            k.own.insert(own_key(session, s.ms, learn::words_key(&snippet)));
            if let Some(tool) = &s.rejected_tool {
                k.own.insert(own_key(session, s.ms, learn::words_key(&format!("{}: {snippet}", &**tool))));
            }
            let shown = crate::presence::first_line(correction);
            if !shown.is_empty() {
                k.prompts.insert(prompt_key(&crate::presence::safe(session), &shown));
            }
            for text in [or_empty(s.task.as_ref()), or_empty(s.agent.as_ref())] {
                needles(text, NEEDLE_BYTES, &mut k.said);
            }
            if let Some(subject) = s.regret.as_ref().and_then(|r| r.fix_subject.as_ref()).filter(|t| !t.is_empty()) {
                k.subjects.insert(subject_key(session, subject));
                k.subjects.insert(subject_key(session, &crate::stats::excerpt(subject, crate::stats::FEED_CHARS)));
                k.finders.insert(finder_key(session));
            }
            if k.gone.contains_key(&*id.id) {
                return;
            }
            let words = s.w.unwrap_or_else(|| learn::words_key(correction));
            let from_call = learn::from_call_id(&id.id, session);
            let prompt = s.rejected_tool.is_none() && or_empty(s.via.as_ref()).is_empty() && !is_regret;
            k.gone.insert(id.id.to_string(), Gone { id: id.id.to_string(), session: session.to_string(), ms: s.ms, words, from_call, prompt });
        });
    }
    k
}

/// The ids of the constraints ratified from one of `lessons`, and of those among `asked` (ids asked for
/// that name no lesson or episode here), over the constraints file and its copies. conscience.rs
/// `constraints` delivers a constraint under its own id, so the judge's reasons, a hook's answer and the
/// statistics name that id, never the lesson's: it is erased with the lesson, or alone when asked for
/// by that id (its lesson may never have reached this store). An id that is a lesson of the store
/// (`is_lesson`) is left out, so a clash never takes a kept lesson. One borrowed pass per file, O(its
/// bytes).
fn ratified(targets: &[Target], lessons: &HashSet<String>, asked: &HashSet<&str>, is_lesson: &impl Fn(&str) -> bool) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if lessons.is_empty() && asked.is_empty() {
        return out;
    }
    for t in targets.iter().filter(|t| t.rule == Rule::Constraints) {
        each_line(&t.path, |line| {
            let Ok(c) = serde_json::from_str::<ConstraintOf>(line) else { return };
            let id = c.id.trim();
            let reached = lessons.contains(c.lesson.trim()) || asked.contains(id);
            if !id.is_empty() && reached && !lessons.contains(id) && !is_lesson(id) && !out.contains(id) {
                out.insert(id.to_string());
            }
        });
    }
    out
}

/// An erase being planned or applied: its plan, the sets its passes judge lines by, and what they found.
struct Erase {
    plan: Plan,
    sets: Sets,
    found: Found,
    /// Passes run again (`after_held`): their counts join the file's.
    again: bool,
}

/// The plan of erasing `ids` before any pass: the lessons and episodes they reach, with the keys and
/// sets to judge lines by. An erase pending in a file that cannot be read blocks it (`Plan::blocked`).
fn prepare(home: &Path, ids: &[&str], targets: &[Target]) -> Erase {
    let mut plan = Plan { home: home.to_path_buf(), ..Plan::default() };
    match pending(home) {
        Pending::Open(r) => plan.pending = Some(r),
        Pending::Unreadable => plan.blocked = Some(home.join(PENDING)),
        Pending::None | Pending::Recorded => {}
    }
    let mut e = Erase { plan, sets: Sets::default(), found: Found::default(), again: false };
    if e.plan.blocked.is_some() {
        return e;
    }
    let plan = &mut e.plan;
    let before = Erased::read(home);
    let g = graph(targets);
    let is_lesson = |id: &str| g.episodes_of.contains_key(id) || before.lessons.contains(id);
    let (mut lesson_seeds, mut episode_seeds): (Vec<String>, Vec<String>) = ids.iter().map(|id| (*id).to_string()).partition(|id| is_lesson(id));
    if let Some(p) = &plan.pending {
        lesson_seeds.extend(p.lessons.iter().cloned());
        episode_seeds.extend(p.episodes.iter().map(|e| e.id.clone()));
    }
    let (mut lessons, mut episodes) = closure(&g, lesson_seeds, episode_seeds);
    // The episodes' keys from their lines, else from the interrupted erase's record, else bare.
    let Keys { gone: mut keys, said, subjects, finders, prompts, own } = keys(targets, &episodes);
    for e in plan.pending.iter().flat_map(|p| &p.episodes) {
        keys.entry(e.id.clone()).or_insert_with(|| e.clone());
    }
    let episode = |id: &str| keys.contains_key(id) || g.lessons_of.contains_key(id) || before.episodes.contains(id);
    // An id that is no lesson or episode may be a constraint's own: the id borg delivers it under.
    let asked: HashSet<&str> = ids.iter().copied().filter(|id| !is_lesson(id) && !episode(id)).collect();
    plan.constraints = ratified(targets, &lessons, &asked, &|id| g.episodes_of.contains_key(id));
    // Asked for but known nowhere: a typo, or another collective's id. Nothing is erased then.
    let known = |id: &str| is_lesson(id) || episode(id) || plan.constraints.contains(id);
    plan.unknown = ids.iter().filter(|id| !known(id)).map(|id| (*id).to_string()).collect();
    if !plan.unknown.is_empty() {
        return e;
    }
    // A constraint asked for by its own id seeded the walk as an episode: it is none.
    episodes.retain(|id| !asked.contains(id.as_str()));
    plan.lessons = lessons.iter().map(|l| (l.clone(), g.lines.get(l).copied().unwrap_or(0))).collect();
    plan.episodes = episodes.iter().map(|e| (e.clone(), keys.remove(e).unwrap_or_else(|| Gone { id: e.clone(), ..Gone::default() }))).collect();
    lessons.extend(plan.constraints.iter().cloned());
    plan.done_before = lessons.iter().all(|l| before.lessons.contains(l)) && episodes.iter().all(|e| before.episodes.contains(e));
    let decisions = lessons.iter().filter_map(|l| l.strip_prefix(QUEEN_LESSON)).map(str::to_string).collect();
    let mut sets = Sets { lessons, episodes, subjects, finders, prompts, own, decisions, words: matcher(&said), ..Sets::default() };
    drop(said);
    for e in plan.episodes.values().filter(|e| !e.session.is_empty()) {
        sets.events.insert(event_key(&e.session, e.ms));
        // The record's words key: an event's text whole, for an episode whose lines an interrupted erase
        // removed already.
        sets.own.insert(own_key(&e.session, e.ms, e.words));
        sets.sessions.insert(crate::notes::safe(&e.session));
    }
    sets.hashes = plan.pending.iter().flat_map(|p| &p.hashes).filter_map(|h| crate::mesh::lower_hex::<32>(h)).collect();
    plan.out_of_reach = out_of_reach(home, &sets, &plan.episodes, &g.moved);
    // An interrupted erase's record has a boundary only once it rewrote the outcome log: it stays.
    plan.at = plan.pending.as_ref().and_then(|p| p.at);
    e.sets = sets;
    e
}

/// `e` with the path of the file it happened at, so a failed erase names the file that stops it.
fn at_file(path: &Path, e: &std::io::Error) -> std::io::Error {
    std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

impl Erase {
    /// Every pass without writing, then the caches and what is derived: the dry run.
    fn dry_run(&mut self, targets: &[Target]) -> std::io::Result<()> {
        targets.iter().try_for_each(|t| self.run(t, false))?;
        self.caches(false)?;
        self.derived();
        Ok(())
    }

    /// `t`'s pass, or its deletion whole, into the plan; writing with `writes`. The queen questions the
    /// queue's pass removes join the sets, for the statistics after it. An error names `t`'s file.
    fn run(&mut self, t: &Target, writes: bool) -> std::io::Result<()> {
        let rule = match t.rule {
            Rule::Leftover => {
                if writes {
                    remove(&t.path).map_err(|e| at_file(&t.path, &e))?;
                }
                self.plan.deleted.push((t.path.clone(), Deleted::Leftover));
                return Ok(());
            }
            // No erased lesson, or no erased episode: no line of these can change.
            Rule::Lessons | Rule::Cues | Rule::Constraints | Rule::Outcomes if self.sets.lessons.is_empty() => return Ok(()),
            Rule::Episodes | Rule::Reasoning if self.sets.episodes.is_empty() => return Ok(()),
            // No synced line removed: no origin record can go. `after_held` passes it again for the
            // hashes its later passes find.
            Rule::Origins if self.sets.hashes.is_empty() && self.found.hashes.is_empty() => return Ok(()),
            Rule::State if self.sets.of_session(&t.path) => Rule::Said,
            rule => rule,
        };
        let (sets, found) = (&self.sets, &mut self.found);
        let (count, len) = pass(&t.path, writes, |line| judge(rule, line, sets, t.synced, found)).map_err(|e| at_file(&t.path, &e))?;
        if t.rule == Rule::Queen {
            self.sets.queen.extend(self.found.queen.drain());
        }
        // An erase run again whose pending record has no boundary may have stopped between the log's
        // rename and that record: the log's length now is the boundary then. It may count a few later
        // records as before the erase, and fails none.
        let rerun = writes && self.plan.pending.is_some() && self.plan.at.is_none();
        if t.rule == Rule::Outcomes && t.path == self.plan.home.join("outcomes.jsonl") && (count.any() || rerun) {
            self.plan.at = Some(len);
        }
        if !count.any() {
            return Ok(());
        }
        match self.again.then(|| self.plan.files.iter_mut().find(|(p, _)| *p == t.path)).flatten() {
            Some((_, c)) => {
                c.removed += count.removed;
                c.changed += count.changed;
            }
            None => self.plan.files.push((t.path.clone(), count)),
        }
        Ok(())
    }

    /// Whether `t` would change: `run` without writing, its counts left out of the plan. What it found
    /// (queen questions, synced lines' hashes) stays, for the passes after it.
    fn changes(&mut self, t: &Target) -> std::io::Result<bool> {
        let (files, deleted) = (self.plan.files.len(), self.plan.deleted.len());
        self.run(t, false)?;
        let changed = self.plan.files.len() > files || self.plan.deleted.len() > deleted;
        self.plan.files.truncate(files);
        self.plan.deleted.truncate(deleted);
        Ok(changed)
    }

    /// The caches derived from the outcome log, when the erase rewrote it (`at`): deleted with `writes`,
    /// since their checks miss an edit that keeps a log's length (module doc "Where").
    fn caches(&mut self, writes: bool) -> std::io::Result<()> {
        if self.plan.at.is_none() {
            return Ok(());
        }
        for f in [crate::facts::FILE, crate::facts::REGRETS_FILE, crate::select::summary::CACHE] {
            let p = self.plan.home.join(f);
            if p.exists() {
                if writes {
                    remove(&p).map_err(|e| at_file(&p, &e))?;
                }
                self.plan.deleted.push((p, Deleted::Cache));
            }
        }
        Ok(())
    }

    /// Once the passes are through: the synced lines they removed, the reach plan and vector index that
    /// name an erased lesson, and the git notes of the removed reasoning excerpts (out of reach), into
    /// the plan.
    fn derived(&mut self) {
        self.plan.hashes.extend(self.found.hashes.iter().copied());
        let home = &self.plan.home;
        let reach_plan = home.join("reach-plan.json");
        if std::fs::read(&reach_plan).is_ok_and(|b| self.sets.named(&b)) {
            self.plan.deleted.push((reach_plan, Deleted::ReachPlan));
        }
        self.plan.vectors = crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| self.sets.lessons.contains(id));
        let notes = std::mem::take(&mut self.found.notes);
        self.plan.notes(&notes);
    }

    /// The passes under the store's locks (module doc "Safety"): every target but the outcome log, the
    /// files whose writers lock them, which `after_held` rewrites, and the episode files, which `last`
    /// rewrites. Of the locked files, only the ones a pass without writing finds changing are returned,
    /// and the outcome log when a lesson is erased. A synced log `changing` names (`apply`'s pass without
    /// writing found it changing, under the same locks) is not passed again for that.
    fn under_held<'t>(&mut self, targets: &'t [Target], changing: &HashSet<&Path>) -> std::io::Result<Vec<&'t Target>> {
        let outcomes = self.plan.home.join("outcomes.jsonl");
        let mut later = Vec::new();
        for t in targets.iter().filter(|t| t.rule != Rule::Episodes) {
            if t.path == outcomes {
                if !self.sets.lessons.is_empty() {
                    later.push(t);
                }
            } else if t.lock == Lock::Kept && crate::live::lock_path(t.lock_file()).exists() {
                if (t.synced && changing.contains(t.path.as_path())) || self.changes(t)? {
                    later.push(t);
                }
            } else {
                self.run(t, true)?;
            }
        }
        Ok(later)
    }

    /// The hashes the writing passes found, into the plan, and the pending record written again when
    /// they or the outcome log's boundary changed since `was` (the hash count and boundary it holds):
    /// an erase stopped after this keeps every synced line it removed guarded.
    fn keep_pending(&mut self, was: &mut (usize, Option<u64>), record: &impl Fn(&Plan) -> Record) -> std::io::Result<()> {
        self.plan.hashes.extend(self.found.hashes.iter().copied());
        let now = (self.plan.hashes.len(), self.plan.at);
        if now != *was {
            write_pending(&self.plan.home, &record(&self.plan))?;
            *was = now;
        }
        Ok(())
    }

    /// The passes once the store's locks are let go: each of `later` under its own lock, the outcome
    /// log under the selection's decision lock with the caches derived from it; then the statistics and
    /// origin records again when these passes found queen questions or synced lines the first did not.
    /// The pending record gets the hashes these passes found, and the outcome log's boundary once the
    /// log is rewritten (`keep_pending`).
    fn after_held(&mut self, later: &[&Target], targets: &[Target], was: &mut (usize, Option<u64>), record: &impl Fn(&Plan) -> Record) -> std::io::Result<()> {
        let outcomes = self.plan.home.join("outcomes.jsonl");
        let (queen, hashes) = (self.sets.queen.len(), self.found.hashes.len());
        for t in later.iter().filter(|t| t.path != outcomes) {
            crate::live::locked(t.lock_file(), || self.run(t, true))?;
        }
        self.keep_pending(was, record)?;
        // Without the outcome log to rewrite or a boundary to delete the caches for, the decision lock
        // guards nothing here: an erase of episodes alone never waits for a hook's check.
        if later.iter().any(|t| t.path == outcomes) || self.plan.at.is_some() {
            // hook.rs `decide` holds it while it reads the log's tail into the summary and appends the
            // graded record naming it: the log and the summary change together, never between.
            let _decide = crate::live::hold(&crate::select::summary::cache_path(&self.plan.home.join("lessons.jsonl")));
            if let Some(t) = later.iter().find(|t| t.path == outcomes) {
                self.run(t, true)?;
            }
            self.keep_pending(was, record)?;
            self.caches(true)?;
        }
        let (more_queen, more_hashes) = (self.sets.queen.len() > queen, self.found.hashes.len() > hashes);
        if more_queen || more_hashes {
            self.again = true;
            for t in targets.iter().filter(|t| (more_queen && t.rule == Rule::Stats) || (more_hashes && t.rule == Rule::Origins)) {
                if crate::live::lock_path(t.lock_file()).exists() {
                    crate::live::locked(t.lock_file(), || self.run(t, true))?;
                } else {
                    self.run(t, true)?;
                }
            }
        }
        Ok(())
    }

    /// The episode files, rewritten last under their locks, retaken in `borg learn`'s order: the
    /// matchers of the state files, the presence records and the statistics (`Sets::words`,
    /// `prompts`, `own`, `subjects`) come from these lines, so an erase stopped before this still finds
    /// them when run again. No pass after this one needs them.
    fn last(&mut self, targets: &[Target]) -> std::io::Result<()> {
        let _held: Vec<_> = HELD[1..].iter().map(|f| crate::live::hold(&self.plan.home.join(f))).collect();
        targets.iter().filter(|t| t.rule == Rule::Episodes).try_for_each(|t| self.run(t, true))
    }
}

/// Removes `path`; one already gone is no error.
fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The lessons and episodes the seeds reach (module doc "What is erased"): a breadth-first walk over the
/// episode lists, each id once.
fn closure(g: &Graph, lessons: Vec<String>, episodes: Vec<String>) -> (HashSet<String>, HashSet<String>) {
    let (mut ls, mut es): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    let mut todo: VecDeque<(bool, String)> = lessons.into_iter().map(|l| (true, l)).chain(episodes.into_iter().map(|e| (false, e))).collect();
    while let Some((lesson, id)) = todo.pop_front() {
        let (seen, next) = if lesson { (&mut ls, g.episodes_of.get(&id)) } else { (&mut es, g.lessons_of.get(&id)) };
        if seen.contains(&id) {
            continue;
        }
        todo.extend(next.into_iter().flatten().map(|n| (!lesson, n.clone())));
        seen.insert(id);
    }
    (ls, es)
}

/// What borg cannot erase: the peers' copies when the collective syncs over the mesh, lessons an outside
/// store absorbed, the transcripts of the sessions an erased lesson was delivered to, the hand-offs
/// offered from an erased episode's session, whose briefs live on the repos' remotes, the messages to or
/// from that session (a veto sent from another machine carries the engineer's words), and that
/// session's transcript, which the coding harness keeps. The hand-off log and `messages.jsonl` are one
/// pass each, only when an erased episode has a session.
fn out_of_reach(home: &Path, sets: &Sets, episodes: &BTreeMap<String, Gone>, moved: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    if syncs(home) {
        out.push(
            "this collective syncs over the mesh: its peers keep the erased lines of the synced logs (lessons, constraints, reasoning), \
             and the next sync brings them back here, where borg never delivers them; erases do not travel to peers yet. \
             Stop the mesh on every member, run this erase on each, then start it again; running it again here removes what came back"
                .to_string(),
        );
    }
    if !sets.lessons.is_empty() {
        out.push(
            "the transcripts of the sessions an erased lesson was delivered to: the agent saw its question there, \
             and the coding harness keeps them; borg does not change them"
                .to_string(),
        );
        out.extend(other_collectives(home, sets, moved));
        let absorbed = crate::absorb::latest(&crate::absorb::path(home), None);
        let mut held: Vec<_> = absorbed.values().filter(|r| r.absorbed() && sets.lessons.contains(&r.id)).collect();
        held.sort_by(|a, b| a.id.cmp(&b.id));
        for r in held {
            let note = r.note.as_deref().map_or_else(String::new, |n| format!(" (held in {})", crate::stats::excerpt(n, 80)));
            out.push(format!("lesson {} is absorbed by a store outside borg{note}: that copy is not borg's to erase", r.id));
        }
    }
    let sessions: BTreeSet<&str> = episodes.values().map(|e| e.session.as_str()).filter(|s| !s.is_empty()).collect();
    if sessions.is_empty() {
        return out;
    }
    let log = crate::handoff::log_text(home);
    let mut offers: BTreeSet<&str> = BTreeSet::new();
    for line in log.lines() {
        let Some([kind, id, session]) = crate::jsonl::pick(line, ["kind", "id", "session"]) else { continue };
        if kind.as_str() == Some("offer")
            && session.as_str().is_some_and(|s| sessions.contains(s))
            && let crate::jsonl::Scalar::Str(Cow::Borrowed(id)) = id
        {
            offers.insert(id);
        }
    }
    for id in offers {
        out.push(format!(
            "hand-off {id} was offered from an erased episode's session: its brief and state stay on the repos' remotes until `borg handoff done {id}`"
        ));
    }
    let messages = crate::msg::path(home);
    let mut n = 0usize;
    // A dry pass, O(the file's bytes); `messages.jsonl` holds 8 days at most (msg.rs `bound`).
    let _ = pass(&messages, false, |line| {
        n += usize::from(names(line, &|t: &str| sessions.contains(t)));
        Edit::Keep
    });
    if n > 0 {
        out.push(format!(
            "{}: {n} message(s) to or from an erased episode's session (a veto sent from another machine carries the engineer's words) \
             stay (and on the peers, when the collective syncs) until borg drops them {} days after they were sent; this erase does not change messages",
            crate::msg::FILE,
            crate::msg::TTL_MS / crate::clock::DAY_MS
        ));
    }
    for s in sessions {
        out.push(format!(
            "session {s}: the coding harness's own transcript of it, which borg captured the episode from, still holds the words; borg does not change it"
        ));
    }
    out
}

/// The other collectives on this machine an erased lesson's text lives in, by `borg move` (moves.rs): it
/// keeps its id there, and an erase reaches one store. A lesson moved here (`PLACED_FILE`) left its older
/// versions and its episodes in the collective it came from; one moved away (`moved`, its tombstone
/// here) lives on in the one it went to, which this store does not name. One pass over `PLACED_FILE`.
fn other_collectives(home: &Path, sets: &Sets, moved: &HashSet<String>) -> Vec<String> {
    let mut from: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    each_line(&home.join(crate::moves::PLACED_FILE), |line| {
        if let Ok(p) = serde_json::from_str::<PlacedOf>(line)
            && sets.lessons.contains(&*p.id)
        {
            crate::jsonl::slot(&mut from, &p.id, BTreeSet::new).insert(p.from.as_deref().unwrap_or("another collective").to_string());
        }
    });
    let mut out = Vec::new();
    for (id, froms) in &from {
        for f in froms {
            out.push(format!(
                "lesson {id} was moved here from collective {f}: its older versions and the episodes it was learned from stay there; \
                 run `borg memory forget {id} --dir <a repo of {f}>` too"
            ));
        }
    }
    let mut away: Vec<&String> = moved.iter().filter(|l| sets.lessons.contains(*l)).collect();
    away.sort();
    out.extend(away.into_iter().map(|id| {
        format!(
            "lesson {id} was moved from here to another collective (`borg move`): its text lives on there; \
             run `borg memory forget {id} --dir <a repo of that collective>` too"
        )
    }));
    out
}

/// Whether the collective at `home` syncs over the mesh: this node has a mesh identity, members or
/// peers (borg-mesh identity.rs, membership.rs, peers.rs).
fn syncs(home: &Path) -> bool {
    let dir = crate::mesh::dir(home);
    ["node.key", "membership.json", "peers.json"].iter().any(|f| dir.join(f).is_file())
}

/// Writes `r` to [`PENDING`] whole and durably: a temporary file, synced, renamed into place, and the
/// directory synced, so it is on disk before the first rewrite is.
fn write_pending(home: &Path, r: &Record) -> std::io::Result<()> {
    let path = home.join(PENDING);
    let t = tmp_of(&path);
    let mut tmp = TmpFile(Some(t.clone()));
    let mut f = std::fs::File::create(&t)?;
    writeln!(f, "{}", serde_json::to_string(r)?)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&t, &path)?;
    tmp.0 = None;
    // A directory cannot be opened for syncing everywhere; where it can, its sync must succeed.
    if let Ok(dir) = std::fs::File::open(home) {
        dir.sync_all()?;
    }
    Ok(())
}

/// Appends the record `line` to `erased.jsonl` at `path` durably, under its lock: a last line a failed
/// append left without its end is ended first (as handoff/wal.rs `log` does), so the record never joins
/// it, and the file is synced (its directory too when new) before `erasing.json` is removed.
fn append_record(path: &Path, line: &str) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(path)?;
    let len = f.metadata()?.len();
    let torn = len > 0 && {
        let mut last = [0u8];
        f.seek(SeekFrom::Start(len - 1))?;
        f.read_exact(&mut last)?;
        last[0] != b'\n'
    };
    let lead = if torn { "\n" } else { "" };
    f.write_all(format!("{lead}{line}\n").as_bytes())?;
    f.sync_all()?;
    if new && let Some(dir) = path.parent().and_then(|d| std::fs::File::open(d).ok()) {
        dir.sync_all()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- apply

/// Erases `ids` from the store `home` (module doc): planned once under the store's locks (the synced
/// logs passed without writing for `erasing.json`'s hashes) and applied there but for the episode
/// files, then the files whose writers lock them and the outcome log under their own locks, the episode
/// files, the derived caches and the vector index, then the record, appended last. `by` is the
/// engineer, `now` the record's time. A run that finds nothing left writes nothing.
///
/// # Errors
/// An erase pending in a file that cannot be read (nothing changed then), or a write that failed: the
/// erase stays pending then, and a run again finishes it.
pub fn apply(home: &Path, ids: &[&str], by: &str, now: i64) -> Result<Plan, String> {
    // One erase at a time. Only an erase takes this lock, and first: no lock order to keep with others.
    let _one = crate::live::hold(&home.join(PENDING));
    let held: Vec<_> = HELD.iter().map(|f| crate::live::hold(&home.join(f))).collect();
    match pending(home) {
        // The leftover of an erase that finished: `erased.jsonl` holds its record.
        Pending::Recorded => {
            let _ = std::fs::remove_file(home.join(PENDING));
        }
        // Dropping it would drop the guard of what that erase reached, which nothing else names.
        Pending::Unreadable => return Err(unreadable(&home.join(PENDING))),
        Pending::None | Pending::Open(_) => {}
    }
    let targets = targets(home);
    let mut e = prepare(home, ids, &targets);
    if let Some(p) = &e.plan.blocked {
        return Err(unreadable(p));
    }
    if !e.plan.unknown.is_empty() {
        return Ok(e.plan);
    }
    // Passes without writing, on a copy of the plan. Only an erase that reaches nothing new, with none
    // pending, can find nothing left: every file is passed then, to see. Otherwise only the synced logs
    // are, for the hashes `erasing.json` holds before the first rewrite.
    let unchanged = |e: std::io::Error| format!("{e}; nothing was changed");
    let mut dry = Erase { plan: e.plan.clone(), sets: e.sets.clone(), found: Found::default(), again: false };
    if e.plan.done_before && e.plan.pending.is_none() {
        dry.dry_run(&targets).map_err(unchanged)?;
        if dry.plan.is_empty() {
            return Ok(dry.plan);
        }
    } else {
        targets.iter().filter(|t| t.synced).try_for_each(|t| dry.run(t, false)).map_err(unchanged)?;
    }
    let fail = |e: std::io::Error| format!("{e}; the erase is pending in {}: run it again to finish", home.join(PENDING).display());
    // Written before the first rewrite, with the hashes the dry passes saw: an erase stopped from here
    // on stays guarded, and a run again finishes it. Before it is written no rewrite ran.
    e.plan.hashes.extend(dry.found.hashes);
    let record = |p: &Plan| p.record(now, by);
    write_pending(home, &record(&e.plan)).map_err(unchanged)?;
    let mut was = (e.plan.hashes.len(), e.plan.at);
    // The files the dry passes found changing: a synced log among them is not passed again to see.
    let changing: HashSet<&Path> = dry.plan.files.iter().map(|(p, _)| p.as_path()).chain(dry.plan.deleted.iter().map(|(p, _)| p.as_path())).collect();
    let later = e.under_held(&targets, &changing).map_err(fail)?;
    // A synced line appended since the dry pass and removed by the writing one.
    e.keep_pending(&mut was, &record).map_err(fail)?;
    // A writer that holds its own file's lock and then asks for one of these (the transcript sweep
    // holds a session's `.swept` and records into `episodes.jsonl`) is never waited for while these
    // are held.
    drop(held);
    e.after_held(&later, &targets, &mut was, &record).map_err(fail)?;
    e.last(&targets).map_err(fail)?;
    e.derived();
    for (p, _) in e.plan.deleted.iter().filter(|(_, why)| *why == Deleted::ReachPlan) {
        remove(p).map_err(fail)?;
    }
    let lessons = home.join("lessons.jsonl");
    if e.plan.vectors {
        crate::vectors::drop_index(&lessons).map_err(fail)?;
    }
    let plan = e.plan;
    let rec = plan.record(now, by);
    let line = serde_json::to_string(&rec).map_err(|e| e.to_string())?;
    crate::live::locked(&home.join(FILE), || append_record(&home.join(FILE), &line)).map_err(fail)?;
    // `erasing.json` is the only guard left until the record reads back: one glued to a torn line, or
    // lost, would drop every guard of this erase.
    if !recorded(home, rec.ms, &rec.by) {
        return Err(fail(std::io::Error::other(format!("the record does not read back from {}", home.join(FILE).display()))));
    }
    let _ = std::fs::remove_file(home.join(PENDING));
    if plan.vectors {
        crate::vectors::refresh(&lessons);
    }
    Ok(plan)
}

/// Why an erase pending in `path`, unreadable, stops the next: what it reached is unknown.
fn unreadable(path: &Path) -> String {
    format!(
        "{} holds an erase that stopped midway, but it cannot be read; nothing was changed. Note the ids it names, remove it, then run that erase again",
        path.display()
    )
}

// ---------------------------------------------------------------- the command

/// `borg memory forget <id>... [--apply]` in the collective `collective` at `home`, run from `cwd`; the
/// exit code.
#[must_use]
pub fn main(collective: &str, home: &Path, cwd: &str, ids: &[&str], apply_it: bool) -> i32 {
    let result = if apply_it { apply(home, ids, &learn::engineer(cwd), learn::now_ms()) } else { Ok(plan(home, ids)) };
    match result {
        Ok(p) => {
            for l in p.describe(collective) {
                println!("{l}");
            }
            if !p.unknown.is_empty() || p.blocked.is_some() || p.error.is_some() {
                return 1;
            }
            match (apply_it, p.is_empty()) {
                (_, true) => {}
                (true, false) => println!("erased: this cannot be undone"),
                (false, false) => println!("dry run: nothing changed; run it again with --apply"),
            }
            0
        }
        Err(e) => {
            eprintln!("borg memory forget: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::Episode;

    /// A test's store directory, removed when the test ends.
    struct Temp(PathBuf);

    impl std::ops::Deref for Temp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> Temp {
        let d = std::env::temp_dir().join(format!("borg-forget-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Temp(d)
    }

    fn put(path: &Path, lines: &[String]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().flat_map(|l| [l.as_str(), "\n"]).collect();
        std::fs::write(path, text).unwrap();
    }

    /// Every file under `dir` whose bytes hold `needle`.
    fn holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if memchr::memmem::find(&std::fs::read(&p).unwrap(), needle.as_bytes()).is_some() {
                    out.push(p);
                }
            }
        }
        out
    }

    /// Every file under `dir` with its bytes.
    fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else {
                    out.insert(p.clone(), std::fs::read(&p).unwrap());
                }
            }
        }
        out
    }

    const SECRET: &str = "the vault code is 7319";
    const KEEP: &str = "prefer small commits";

    fn lesson(id: &str, version: u32, question: &str, episodes: &[&str]) -> String {
        serde_json::to_string(&learn::Lesson {
            id: id.into(),
            origin_ms: 1,
            repo: "app".into(),
            question: question.into(),
            episodes: episodes.iter().map(ToString::to_string).collect(),
            version,
            history: if version > 1 { vec![serde_json::json!({"question": question})] } else { Vec::new() },
            engineers: vec!["ann@example.com".into()],
            ..learn::Lesson::default()
        })
        .unwrap()
    }

    fn episode(id: &str, session: &str, ms: i64, words: &str) -> Episode {
        Episode { id: id.into(), ms, repo: "app".into(), session: session.into(), correction: words.into(), ..Episode::default() }
    }

    /// A store with the lesson `Lsec` (two versions, its text in each and in its history) learned from
    /// episode `e1`, and the lesson `Lkeep` from `e2`, with the files that name them.
    fn store(name: &str) -> Temp {
        let home = temp(name);
        let e1 = episode("e1", "s1", 1000, &format!("no, {SECRET}"));
        let e2 = episode("e2", "s2", 2000, KEEP);
        put(
            &home.join("lessons.jsonl"),
            &[lesson("Lsec", 1, SECRET, &["e1"]), lesson("Lkeep", 1, KEEP, &["e2"]), lesson("Lsec", 2, &format!("{SECRET}, really"), &["e1"])],
        );
        put(&home.join("lessons.jsonl.bak-2026-10-30"), &[lesson("Lsec", 1, SECRET, &["e1"]), lesson("Lkeep", 1, KEEP, &["e2"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&e1).unwrap(), serde_json::to_string(&e2).unwrap()]);
        let cand = Episode { kind: learn::candidates::KIND.into(), ..episode("e1", "s1", 1000, &format!("no, {SECRET}")) };
        put(&home.join(learn::candidates::FILE), &[serde_json::to_string(&cand).unwrap()]);
        put(
            &home.join("cues.jsonl"),
            &[
                serde_json::json!({"id": "Lsec", "version": 2, "key": "k", "cues": [{"kind": "prompt", "text": SECRET}], "ms": 3}).to_string(),
                serde_json::json!({"id": "Lkeep", "version": 1, "key": "k2", "cues": [{"kind": "prompt", "text": KEEP}], "ms": 3}).to_string(),
            ],
        );
        put(
            &home.join("outcomes.jsonl"),
            &[
                serde_json::json!({"kind": "asked_then_changed", "session": "s3", "lessons": ["Lsec", "Lkeep"], "ms": 5, "repo": "app",
                "reasons": [format!("it kept {SECRET}"), format!("{KEEP} applied")], "judge": 3, "future_field": 1.5})
                .to_string(),
                serde_json::json!({"kind": "graded", "session": "s3", "lessons": ["Lkeep", "Lsec"], "ms": 4, "repo": "app",
                "whys": [KEEP, format!("about {SECRET}")], "moves": ["edit"]})
                .to_string(),
                serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lkeep"], "ms": 6, "repo": "app"}).to_string(),
            ],
        );
        put(
            &home.join(crate::veto::FILE),
            &[
                serde_json::json!({"id": "c1", "text": format!("never {SECRET}"), "lesson": "Lsec", "by": "ann@example.com", "ms": 7, "repo": "app"})
                    .to_string(),
                serde_json::json!({"id": "c2", "text": KEEP, "lesson": "Lkeep", "by": "ann@example.com", "ms": 7, "repo": "app"}).to_string(),
            ],
        );
        put(&home.join("reasoning.jsonl"), &[
            serde_json::json!({"kind": "excerpt", "session": "s1", "commit": "abc123", "repo": "app", "episodes": ["e1"], "task": "t", "proposal": SECRET, "ms": 8}).to_string(),
        ]);
        // The erased episode's session holds its words on a line without an id; another session names it.
        put(&home.join("state").join("s1.ctx"), &[format!("no, {SECRET}"), "Lkeep:1".into()]);
        // A bookkeeping line of ids stays whole; a line of text naming the lesson goes.
        put(&home.join("state").join("s2.ctx"), &["#borg-asked Lsec,Lkeep @0123456789ab".into(), format!("#borg-answer Lsec: {SECRET}"), "Lkeep:1".into()]);
        put(&home.join("state").join("s9.proposal"), &[format!("Lsec: {SECRET}."), "Lsec2: unrelated".into()]);
        put(
            &home.join("stats").join("events.jsonl"),
            &[
                serde_json::json!({"kind": "correction", "session": "s1", "ms": 1000, "text": format!("no, {SECRET}"), "why": "pushback"}).to_string(),
                serde_json::json!({"kind": "correction", "session": "s2", "ms": 2000, "text": KEEP, "why": "pushback"}).to_string(),
                serde_json::json!({"kind": "regretted", "session": "s3", "ms": 3000, "lessons": ["Lsec"]}).to_string(),
            ],
        );
        put(
            &home.join("queen").join("queue.jsonl"),
            &[serde_json::json!({"id": "q1", "kind": "reach", "decision_key": "reach:Lsec", "question": SECRET}).to_string()],
        );
        std::fs::write(home.join("select-summary.json"), "{}").unwrap();
        std::fs::write(home.join("beliefs.bin"), "x").unwrap();
        home
    }

    /// The dry run changes nothing; `--apply` leaves no byte of the erased text anywhere under the store,
    /// keeps the other lesson's text and every outcome line and count, writes a record without text, and a
    /// second apply changes nothing.
    #[test]
    fn an_erase_leaves_no_trace_of_the_text_and_keeps_the_rest() {
        let home = store("whole");
        let before = snapshot(&home);
        let p = plan(&home, &["Lsec"]);
        assert!(p.unknown.is_empty() && !p.is_empty(), "{p:?}");
        assert_eq!(p.lessons.keys().collect::<Vec<_>>(), ["Lsec"]);
        assert_eq!(p.episodes.keys().collect::<Vec<_>>(), ["e1"]);
        assert_eq!(snapshot(&home), before, "the dry run changes nothing");
        let shown = p.describe("default").join("\n");
        assert!(shown.contains("lessons.jsonl: remove 2 line(s)") && shown.contains("outcomes.jsonl: clear the text of 2 line(s)"), "{shown}");
        assert!(shown.contains("state/s2.ctx: remove 1 line(s)") && shown.contains("state/s1.ctx: remove 1 line(s)"), "{shown}");
        assert!(shown.contains("session s1: the coding harness's own transcript"), "{shown}");
        assert!(shown.contains("git note on abc123 in app") && shown.contains("4 line hash(es)"), "{shown}");

        let done = apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert!(!done.is_empty());
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new(), "no byte of the text is left");
        assert_eq!(holding(&home, "vault"), Vec::<PathBuf>::new());
        // The id stays only where it is opaque: the record, and the counts of the outcomes and statistics.
        let opaque = [FILE, "outcomes.jsonl", "events.jsonl"];
        let named: Vec<PathBuf> = holding(&home, "\"Lsec\"").into_iter().filter(|p| !opaque.iter().any(|f| p.ends_with(f))).collect();
        assert!(named.is_empty(), "{named:?}");
        assert!(holding(&home, KEEP).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lesson stays");
        assert_eq!(
            std::fs::read_to_string(home.join("state").join("s2.ctx")).unwrap(),
            "#borg-asked Lsec,Lkeep @0123456789ab\nLkeep:1\n",
            "the other lesson's ask stays"
        );
        assert_eq!(std::fs::read_to_string(home.join("state").join("s1.ctx")).unwrap(), "Lkeep:1\n", "the erased session keeps the rest of its state");
        // Outcomes: every line, id and count stays; only the erased lesson's text goes.
        let outcomes = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        let lines: Vec<&str> = outcomes.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains(r#""lessons":["Lsec","Lkeep"]"#) && lines[0].contains(r#""reasons":["","prefer small commits applied"]"#), "{}", lines[0]);
        assert!(lines[0].contains(r#""future_field":1.5"#), "unknown fields keep their bytes");
        assert!(lines[1].contains(r#""whys":["prefer small commits",""]"#), "{}", lines[1]);
        assert_eq!(lines[2], serde_json::json!({"kind": "asked", "session": "s3", "lessons": ["Lkeep"], "ms": 6, "repo": "app"}).to_string());
        assert!(std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap().contains(r#""kind":"regretted""#), "an event of counts stays");
        assert!(!home.join("select-summary.json").exists() && !home.join("beliefs.bin").exists(), "derived caches go");
        assert!(std::fs::read_to_string(home.join("state").join("s9.proposal")).unwrap().contains("Lsec2: unrelated"), "a longer id is no match");
        // The record: ids and keys, no text.
        let rec = std::fs::read_to_string(home.join(FILE)).unwrap();
        assert_eq!(rec.lines().count(), 1);
        let r = parse(rec.trim_end()).expect("a well-formed record");
        assert_eq!((r.by.as_ref(), r.ms, r.at), ("ann@example.com", 99, Some(outcomes.len() as u64)));
        assert_eq!(r.episodes[0].words, learn::words_key(&format!("no, {SECRET}")));
        assert_eq!(r.hashes.len(), 4, "two lesson lines, one constraint, one reasoning line: {rec}");
        assert!(!rec.contains("vault") && !home.join(PENDING).exists());
        // Again: nothing left to erase, nothing written.
        let after = snapshot(&home);
        let again = apply(&home, &["Lsec"], "ann@example.com", 100).unwrap();
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(snapshot(&home), after, "a second apply is a no-op");
        assert_eq!(plan(&home, &["nope"]).unknown, ["nope"]);
    }

    /// The guards: the erased episode is held (by id, and by session and words for a recapture under
    /// another id), counts as learned, and the erased lesson is never delivered again.
    #[test]
    fn nothing_erased_comes_back() {
        let home = store("guards");
        apply(&home, &["e1"], "ann@example.com", 99).unwrap();
        let known = learn::Known::read(&home);
        assert!(known.holds(&episode("e1", "s1", 1000, "anything")), "by id");
        assert!(known.holds(&episode("s1-T9", "s1", 1300, &format!("no,  {SECRET}"))), "a recapture by session and words");
        assert!(!known.holds(&episode("e7", "s1", 1000 + learn::SAME_MS, "something new")), "a new prompt later");
        assert!(learn::candidates::known(&home, None).holds(&episode("x", "s1", 1, &format!("no, {SECRET}"))), "a candidate too");
        assert!(learn::learned_episodes(&home).contains("e1"));
        // A lesson line received again is never delivered.
        let mut lines = std::fs::read_to_string(home.join("lessons.jsonl")).unwrap();
        lines.push_str(&lesson("Lsec", 3, "back", &["e1"]));
        lines.push('\n');
        std::fs::write(home.join("lessons.jsonl"), lines).unwrap();
        let ids: Vec<String> = crate::conscience::load_unweighted(&home.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["Lkeep"]);
        let e = Erased::read(&home);
        assert!(e.lessons.contains("Lsec") && e.episodes.contains("e1") && e.at.is_some());
    }

    /// An erase stopped after the lessons were rewritten (its pending record written, the episodes not)
    /// is still guarded, and a run again finishes it into one record.
    #[test]
    fn an_interrupted_erase_is_guarded_and_finished() {
        let home = store("pending");
        let p = plan(&home, &["Lsec"]);
        write_pending(&home, &p.record(50, "ann@example.com")).unwrap();
        // Only the lessons rewritten, as a run killed then would leave them.
        let sets = Sets { lessons: p.lessons.keys().cloned().collect(), ..Sets::default() };
        pass(&home.join("lessons.jsonl"), true, |l| judge(Rule::Lessons, l, &sets, false, &mut Found::default())).unwrap();
        assert!(learn::Known::read(&home).holds(&episode("e1", "s1", 1000, "x")), "guarded while pending");
        let done = apply(&home, &["Lsec"], "bob@example.com", 99).unwrap();
        assert!(!done.is_empty());
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        let rec = std::fs::read_to_string(home.join(FILE)).unwrap();
        let r = parse(rec.trim_end()).unwrap();
        assert_eq!((r.ms, r.by.as_ref()), (50, "ann@example.com"), "the interrupted erase's record");
        assert!(!home.join(PENDING).exists());
    }

    /// A sweep holds its `.swept` lock and then takes `episodes.jsonl`'s (sweep.rs `sweep` -> learn.rs
    /// `record_new_in`); the erase takes no state file's lock while it holds `episodes.jsonl`'s.
    #[test]
    fn an_erase_and_a_sweep_do_not_deadlock() {
        let home = store("deadlock");
        let swept = home.join("state").join("s7.swept");
        std::fs::write(&swept, "{}\n").unwrap();
        std::fs::write(crate::live::lock_path(&swept), "").unwrap();
        // A session state file that changes, under its lock: rewritten after the store's locks are let go.
        put(&home.join("state").join("s7.ctx"), &[format!("#borg-answer Lsec: {SECRET}")]);
        std::fs::write(crate::live::lock_path(&home.join("state").join("s7.ctx")), "").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (h1, s1) = (home.clone(), swept.clone());
        std::thread::spawn(move || {
            crate::live::locked(&s1, || {
                tx.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
                crate::live::locked(&h1.join("episodes.jsonl"), || ());
            });
        });
        rx.recv().unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let h2 = home.clone();
        std::thread::spawn(move || {
            let _ = apply(&h2, &["Lsec"], "ann@example.com", 99);
            done_tx.send(()).unwrap();
        });
        assert!(done_rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "the erase and the sweep deadlocked");
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
    }

    /// The outcome log is rewritten, and the selection summary deleted, only under the decision lock
    /// hook.rs `decide` holds while it reads the log's tail into the summary.
    #[test]
    fn the_outcome_log_waits_for_the_decision_lock() {
        let home = store("decide");
        let lock = crate::live::hold(&crate::select::summary::cache_path(&home.join("lessons.jsonl"))).unwrap();
        let h = home.clone();
        let erase = std::thread::spawn(move || apply(&h, &["Lsec"], "ann@example.com", 99));
        // Until the erase wrote its pending record; it cannot get further while the lock is held.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !(home.join(PENDING).exists() && Erased::read(&home).lessons.contains("Lsec")) {
            assert!(std::time::Instant::now() < deadline, "the erase never wrote its pending record");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap().contains(SECRET), "not while a check decides");
        assert!(home.join("select-summary.json").exists());
        let pending = Erased::read(&home);
        assert!(pending.lessons.contains("Lsec") && pending.at.is_none(), "guarded, with no boundary the log does not have yet");
        drop(lock);
        erase.join().unwrap().unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert!(!home.join("select-summary.json").exists());
    }

    /// presence.rs keeps the first line of a session's latest prompt for `borg top` for a day
    /// (`<store>/presence/<session>.json`); the erased episode's prompt is that line. It is cleared, the
    /// record's other fields keep their bytes, and another session's record stays.
    #[test]
    fn the_erased_prompt_leaves_no_presence_record() {
        let home = store("presence");
        let rec = serde_json::json!({"session": "s1", "harness": "claude", "collective": "default", "prompt": format!("no, {SECRET}"),
            "event": "prompt", "ms": 1000, "started": 900});
        put(&home.join("presence").join("s1.json"), &[rec.to_string()]);
        let long = format!("{} {SECRET}", "x".repeat(120));
        let cut = serde_json::json!({"session": "s3", "harness": "claude", "collective": "default", "prompt": crate::presence::first_line(&long),
            "event": "prompt", "ms": 1000, "started": 900});
        put(
            &home.join("episodes.jsonl"),
            &[
                std::fs::read_to_string(home.join("episodes.jsonl")).unwrap().trim_end().to_string(),
                serde_json::to_string(&episode("e3", "s3", 3000, &long)).unwrap(),
            ],
        );
        put(
            &home.join("lessons.jsonl"),
            &[std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().trim_end().to_string(), lesson("Lsec", 3, SECRET, &["e1", "e3"])],
        );
        put(&home.join("presence").join("s3.json"), &[cut.to_string()]);
        let other = serde_json::json!({"session": "s2", "prompt": KEEP, "ms": 1, "event": "prompt"}).to_string();
        put(&home.join("presence").join("s2.json"), std::slice::from_ref(&other));
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new(), "no byte of the text is left");
        assert_eq!(holding(&home, "xxxxxxxx"), Vec::<PathBuf>::new(), "a prompt presence.rs cut is matched too");
        let kept = std::fs::read_to_string(home.join("presence").join("s1.json")).unwrap();
        assert_eq!(kept, rec.to_string().replace(&format!("no, {SECRET}"), "") + "\n");
        assert_eq!(std::fs::read_to_string(home.join("presence").join("s2.json")).unwrap(), other + "\n");
    }

    /// The hooks' id-only state lines (`#borg-p`/`#borg-pf` propensities that hook.rs `tagged_p` needs for
    /// every member of a check, `#borg-end-judged`, `#borg-topic`, `#borg-routed`, a queue's lines, and
    /// the `.cost` file's `judge call=` lines that `prefilter.rs` and `judge_length.rs` count) hold no text
    /// and keep the other lessons' bookkeeping; a marker with text naming the lesson goes.
    #[test]
    fn id_only_state_lines_of_other_lessons_stay() {
        let home = store("idlines");
        let ctx = [
            "#borg-p Lsec=0.5,Lkeep=0.25 @0123456789ab",
            "#borg-pf Lsec=1,Lkeep=1 @0123456789ab",
            "#borg-end-judged Lsec,Lkeep",
            "#borg-topic Lsec,Lkeep",
            "#borg-routed Lsec,Lkeep @0123456789ab",
        ];
        let mut lines = ctx.map(String::from).to_vec();
        lines.push(format!("#borg-work Lsec {SECRET}"));
        put(&home.join("state").join("s5.ctx"), &lines);
        let cost = "judge call=1 pending=2 resolved=2 chars=900 returned=Lsec,Lkeep unmatched= verdicts=changed:1 reason_chars=10 model=m:x";
        put(&home.join("state").join("s5.cost"), &[cost.to_string()]);
        let queue = ["Lsec,Lkeep @0123456789ab", "placebo Lsec @0123456789ab", "live-next Lsec,Lkeep"];
        put(&home.join("state").join("s5.queued"), &queue.map(String::from));
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let kept = std::fs::read_to_string(home.join("state").join("s5.ctx")).unwrap();
        assert_eq!(kept.lines().collect::<Vec<_>>(), ctx, "{kept}");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s5.cost")).unwrap().trim_end(), cost);
        assert_eq!(std::fs::read_to_string(home.join("state").join("s5.queued")).unwrap().lines().collect::<Vec<_>>(), queue);
    }

    /// Every `#borg-` marker the crate names is known as one of ids or one with text (`TEXT_MARKERS`): a
    /// new marker makes its author choose, and one with text that `id_marker` would keep fails here.
    #[test]
    fn every_state_marker_is_known() {
        const IDS: [&str; 22] = [
            "#borg-asked",
            "#borg-attention",
            "#borg-candidate",
            "#borg-checking",
            "#borg-early",
            "#borg-end-judged",
            "#borg-episode",
            "#borg-graded",
            "#borg-judged",
            "#borg-live",
            "#borg-live-skip",
            "#borg-p",
            "#borg-pf",
            "#borg-placebo",
            "#borg-pool",
            "#borg-predict-cost",
            "#borg-queued",
            "#borg-routed",
            "#borg-select",
            "#borg-skip",
            "#borg-topic",
            "#borg-unjudged",
        ];
        let marker = regex::Regex::new("#borg-[a-z][a-z-]*").unwrap();
        let mut todo = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut unknown = BTreeSet::new();
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    for m in marker.find_iter(&text).map(|m| m.as_str().trim_end_matches('-')) {
                        if !IDS.contains(&m) && !TEXT_MARKERS.contains(&m) {
                            unknown.insert(format!("{m} ({})", p.display()));
                        }
                    }
                }
            }
        }
        assert!(unknown.is_empty(), "classify these markers as ids or text (TEXT_MARKERS): {unknown:?}");
        for m in IDS {
            assert!(id_marker(format!("{m} L1").as_bytes()), "{m}");
        }
        for m in TEXT_MARKERS {
            assert!(!id_marker(format!("{m} L1 said something").as_bytes()), "{m}");
        }
    }

    #[test]
    fn names_matches_whole_ids_only() {
        let has = |t: &str| t == "L1" || t == "e.1";
        for (line, want) in [
            ("L1", true),
            ("x L1, y", true),
            (r#"["L1"]"#, true),
            ("L1:2:0", true),
            (r"\nL1", true),
            (r"éL1", true),
            ("see L1.", true),
            ("e.1 here", true),
            ("L12", false),
            ("xL1", false),
            ("L1-2", false),
            ("e.12", false),
        ] {
            assert_eq!(names(line.as_bytes(), &has), want, "{line:?}");
        }
    }

    #[test]
    fn a_record_with_text_or_another_shape_is_refused() {
        let ok = serde_json::to_string(&Record { kind: KIND, ms: 1, by: "a".into(), lessons: vec!["L1".into()], ..Record::default() }).unwrap();
        assert!(parse(&ok).is_some());
        assert!(parse(&ok.replace(r#""by""#, r#""text":"x","by""#)).is_none(), "no other field");
        assert!(guard(&ok.replace(r#""by""#, r#""node":"n2","by""#)).is_some(), "a guard reads a later borg's record");
        assert!(parse(&ok.replace(r#""kind":"erase""#, r#""kind":"absorb""#)).is_none());
        assert!(parse(&ok.replace(r#""hashes":[]"#, r#""hashes":["zz"]"#)).is_none(), "hashes are hex");
    }

    /// An erased veto's and an erased review finding's statistics events carry their words without
    /// naming the episode: both go; another session's event of the same kind stays.
    #[test]
    fn an_erased_veto_or_review_finding_leaves_no_event_text() {
        let home = temp("veto-event");
        let secret = "never touch the vault 4411 code";
        let subject = "vault 4411 left in the config";
        let veto = Episode { kind: crate::veto::KIND.into(), ..episode("no-s5-5000", "s5", 5000, secret) };
        let regret = learn::regret::Regret { fix_subject: subject.into(), ..learn::regret::Regret::default() };
        let finding = Episode { kind: learn::regret::KIND.into(), regret: Some(regret), ..episode("Vwf_1#3", "s6", 6000, &format!("Fixed later: {subject}")) };
        put(&home.join("lessons.jsonl"), &[lesson("Lveto", 1, "ask before touching it", &["no-s5-5000", "Vwf_1#3"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&veto).unwrap(), serde_json::to_string(&finding).unwrap()]);
        let events = [
            serde_json::json!({"kind": "veto", "session": "s5", "ms": 5000, "text": secret, "why": "prompt"}).to_string(),
            // review_fix.rs writes it now, not at the episode's time.
            serde_json::json!({"kind": "review_finding", "session": "s6", "ms": 9000, "text": subject, "why": "high"}).to_string(),
            serde_json::json!({"kind": "review_finding", "session": "s7", "ms": 9000, "text": "another finding", "why": "high"}).to_string(),
            serde_json::json!({"kind": "veto", "session": "s7", "ms": 5000, "text": "another veto", "why": "prompt"}).to_string(),
        ];
        put(&home.join("stats").join("events.jsonl"), &events);
        put(&home.join("stats").join("backfill.jsonl"), &events[..1]);
        apply(&home, &["Lveto"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "vault 4411"), Vec::<PathBuf>::new());
        let kept = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        assert!(kept.contains("another finding") && kept.contains("another veto"), "{kept}");
        assert_eq!(kept.lines().count(), 4, "every event stays, counted: {kept}");
    }

    /// A correction shorter than `NEEDLE_BYTES` still marks its session's state lines.
    #[test]
    fn a_short_correction_leaves_no_state_line_behind() {
        let home = temp("short");
        let said = "pw hunter2!";
        put(&home.join("lessons.jsonl"), &[lesson("Lpw", 1, "keep passwords out", &["e9"])]);
        put(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e9", "s9", 9000, said)).unwrap()]);
        put(&home.join("state").join("s9.prompts"), &[said.into()]);
        put(&home.join("state").join("s8.prompts"), &["ok".into()]);
        apply(&home, &["Lpw"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "hunter2"), Vec::<PathBuf>::new());
        assert!(home.join("state").join("s8.prompts").exists(), "another session's state stays");
    }

    /// An append while a pass runs makes it pass again, and keeps the line.
    #[test]
    fn an_append_during_the_pass_is_kept() {
        let home = temp("grown");
        let path = home.join("outcomes.jsonl");
        put(&path, &[r#"{"lessons":["L1"]}"#.into(), r#"{"n":1}"#.into()]);
        let mut late = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        let mut first = true;
        let (count, len) = pass(&path, true, |line| {
            if std::mem::take(&mut first) {
                late.write_all(b"{\"n\":2}\n").unwrap();
            }
            if line.starts_with(br#"{"lessons""#) { Edit::Drop } else { Edit::Keep }
        })
        .unwrap();
        assert_eq!(count.removed, 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"n\":1}\n{\"n\":2}\n");
        assert_eq!(len, std::fs::metadata(&path).unwrap().len());
    }

    /// The lines a writer appends to the old file after the length check, through a handle opened
    /// before the rename, join the new file.
    #[test]
    fn an_append_to_the_old_file_after_the_rename_joins_the_new_one() {
        let home = temp("tail");
        let path = home.join("outcomes.jsonl");
        put(&path, &[r#"{"n":1}"#.into()]);
        let mut r = BufReader::new(std::fs::File::open(&path).unwrap());
        let mut late = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        let mut buf = Vec::new();
        let mut count = Count::default();
        stream::<Vec<u8>>(&mut r, &mut buf, &mut |_: &[u8]| Edit::Keep, &mut count, None).unwrap();
        let new = home.join("new");
        std::fs::write(&new, "{\"n\":1}\n").unwrap();
        std::fs::rename(&new, &path).unwrap();
        late.write_all(b"{\"lessons\":[\"L1\"]}\n{\"n\":2}\n").unwrap();
        let more =
            join_tail(&mut r, &mut buf, &mut |l: &[u8]| if l.starts_with(br#"{"lessons""#) { Edit::Drop } else { Edit::Keep }, &mut count, &path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"n\":1}\n{\"n\":2}\n");
        assert_eq!((more, count.removed), (8, 1));
    }

    /// The erased prompt's episode comes back under another id and other words within `SAME_MS`: held.
    #[test]
    fn a_reworded_prompt_of_an_erased_session_is_held() {
        let home = store("prompt");
        apply(&home, &["e1"], "ann@example.com", 99).unwrap();
        let erased = Erased::read(&home);
        assert!(erased.holds(&episode("s1-P2", "s1", 1800, "no, the vault code is 7319!")), "within SAME_MS");
        assert!(!erased.holds(&episode("s1-P3", "s1", 1000 + learn::SAME_MS + 1, "something else")));
    }

    /// An erase pending in a file that cannot be read stops the next run, and its dry run says so.
    #[test]
    fn an_unreadable_pending_erase_stops_the_next_run() {
        let home = store("unreadable");
        std::fs::write(home.join(PENDING), "{\"kind\":\"erase\",").unwrap();
        let without_locks = |m: BTreeMap<PathBuf, Vec<u8>>| m.into_iter().filter(|(p, _)| !is_lock(p)).collect::<BTreeMap<_, _>>();
        let before = without_locks(snapshot(&home));
        let dry = plan(&home, &["Lsec"]);
        assert_eq!(dry.blocked.as_deref(), Some(home.join(PENDING).as_path()));
        assert!(dry.describe("default").join("\n").contains("cannot be read"));
        assert!(apply(&home, &["Lsec"], "ann@example.com", 99).unwrap_err().contains("cannot be read"));
        assert_eq!(without_locks(snapshot(&home)), before, "nothing changed");
    }

    /// A pass that changes nothing creates no temporary file; one that changes a line does.
    #[test]
    fn a_pass_that_changes_nothing_writes_nothing() {
        let home = temp("unchanged");
        let path = home.join("a.jsonl");
        put(&path, &["one".into(), "two".into()]);
        // A directory where the temporary file would go: creating it fails.
        std::fs::create_dir(tmp_of(&path)).unwrap();
        assert_eq!(pass(&path, true, |_| Edit::Keep).unwrap(), (Count::default(), 8));
        assert!(pass(&path, true, |l| if l == b"two" { Edit::Drop } else { Edit::Keep }).is_err());
        std::fs::remove_dir(tmp_of(&path)).unwrap();
        let (count, len) = pass(&path, true, |l| if l == b"two" { Edit::Put("2".into()) } else { Edit::Keep }).unwrap();
        assert_eq!((count.changed, len), (1, 6));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n2\n");
    }

    /// The guards outside this module: a constraint of an erased lesson that arrives again is never
    /// delivered, a regret or review finding recaptured from git history or a workflow's log is known,
    /// and the vector manifest is read by id. (The import's guard: `assimilate_dir.rs`
    /// `an_erased_lesson_is_never_imported_again`; `borg learn`'s done set: `nothing_erased_comes_back`.)
    #[test]
    fn erased_constraints_regrets_and_vectors_are_guarded() {
        let home = store("guards2");
        // A constraint whose lesson id is padded: the loader trims it, and so does the erase.
        let padded = serde_json::json!({"id": "c3", "text": format!("padded {SECRET}"), "lesson": " Lsec ", "by": "ann@example.com", "ms": 7, "repo": "app"});
        let mut text = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        text.push_str(&padded.to_string());
        text.push('\n');
        std::fs::write(home.join(crate::veto::FILE), text).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        let c1 = serde_json::json!({"id": "c1", "text": "never again", "lesson": "Lsec", "by": "ann@example.com", "ms": 7, "repo": "app"}).to_string();
        let mut text = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        text.push_str(&c1);
        text.push('\n');
        std::fs::write(home.join(crate::veto::FILE), text).unwrap();
        let ids: Vec<String> = crate::conscience::load(&home.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        assert!(!ids.iter().any(|i| i == "c1") && ids.iter().any(|i| i == "c2"), "{ids:?}");
        let wanted = ["e1".to_string(), "e-new".to_string()].into();
        assert!(crate::notes::regret::Held::read(&home, &wanted).contains("e1"), "an erased episode is known to the regret paths");
        assert!(!crate::notes::regret::Held::read(&home, &wanted).contains("e-new"));
        let dir = crate::vectors::model::index_dir(&home.join("lessons.jsonl"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(crate::vectors::model::MANIFEST), r#"{"lessons":{"Lkeep":1,"Lsec":2}}"#).unwrap();
        assert!(crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| id == "Lsec"));
        assert!(!crate::vectors::names_any(&home.join("lessons.jsonl"), &|id| id == "Lother"));
    }

    /// `lines` appended to the file at `path`.
    fn append(path: &Path, lines: &[String]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
    }

    /// A constraint asked for by its own id (the id borg delivers and asks about it under) goes alone:
    /// its lesson stays. One whose lesson never reached this store is erased the same way.
    #[test]
    fn a_constraint_asked_for_by_its_own_id_goes_alone() {
        let home = store("constraint-own");
        append(
            &home.join(crate::veto::FILE),
            &[serde_json::json!({"id": "c9", "text": "keep zebra88 sealed", "lesson": "Lnever", "repo": "app", "ms": 8}).to_string()],
        );
        let p = plan(&home, &["c1", "c9"]);
        assert!(p.unknown.is_empty() && p.lessons.is_empty() && p.episodes.is_empty(), "{p:?}");
        assert_eq!(p.constraints.iter().map(String::as_str).collect::<Vec<_>>(), ["c1", "c9"]);
        apply(&home, &["c1", "c9"], "ann@example.com", 99).unwrap();
        let constraints = std::fs::read_to_string(home.join(crate::veto::FILE)).unwrap();
        assert!(!constraints.contains("c1") && !constraints.contains("zebra88") && constraints.contains("c2"), "{constraints}");
        assert!(std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(SECRET), "the lesson stays");
        let rec = std::fs::read_to_string(home.join(FILE)).unwrap();
        let r = parse(rec.trim_end()).unwrap();
        assert_eq!((r.lessons.iter().map(|l| &**l).collect::<Vec<_>>(), r.episodes.len()), (vec!["c1", "c9"], 0));
        assert!(plan(&home, &["c9"]).is_empty(), "erased before: nothing left");
    }

    /// In a collective that syncs, the dry run says the peers bring the lines back, and names the
    /// messages to or from an erased episode's session; the transcripts it was delivered to are named.
    #[test]
    fn the_mesh_and_the_messages_are_out_of_reach() {
        let home = store("reach");
        let plain = plan(&home, &["Lsec"]).out_of_reach.join("\n");
        assert!(!plain.contains("mesh") && !plain.contains(crate::msg::FILE) && plain.contains("delivered to"), "{plain}");
        put(&crate::mesh::dir(&home).join("node.key"), &["k".into()]);
        put(
            &home.join(crate::msg::FILE),
            &[
                serde_json::json!({"v": 1, "id": "m1", "kind": "veto", "by": "engineer:ann@example.com", "to": "s1@n1", "ms": 5, "text": SECRET}).to_string(),
                serde_json::json!({"v": 1, "id": "m2", "kind": "tell", "by": "s2", "to": "all", "ms": 5, "text": KEEP}).to_string(),
            ],
        );
        let reach = plan(&home, &["Lsec"]).out_of_reach.join("\n");
        assert!(reach.contains("syncs over the mesh") && reach.contains(&format!("{}: 1 message(s)", crate::msg::FILE)), "{reach}");
    }

    /// `borg move` keeps a lesson's id in the collective it goes to: the dry run in either store names
    /// the other, where the text lives on.
    #[test]
    fn a_moved_lesson_names_the_other_collective() {
        use crate::moves::{Store, move_lesson};
        let (src, dst) = (store("moved-src"), temp("moved-dst"));
        let from = Store { name: "corp".into(), home: src.to_path_buf(), share: crate::collective::Share::Team };
        let to = Store { name: "oss".into(), home: dst.to_path_buf(), share: crate::collective::Share::Team };
        move_lesson(&from, &to, "Lsec", false, "ann@example.com", &crate::collective::Aliases::default(), true).unwrap();
        let here = plan(&dst, &["Lsec"]).out_of_reach.join("\n");
        assert!(here.contains("Lsec was moved here from collective corp") && here.contains("--dir <a repo of corp>"), "{here}");
        let there = plan(&src, &["Lsec"]).out_of_reach.join("\n");
        assert!(there.contains("Lsec was moved from here to another collective"), "{there}");
        assert!(!plan(&src, &["Lkeep"]).out_of_reach.join("\n").contains("moved"), "a lesson never moved names none");
    }

    /// A rewrite asks whether the bytes before the end it read still read the same, and, for a grown
    /// file, end a line: a grown file whose last line read had no end, or one written anew in place, is
    /// passed again.
    #[test]
    fn a_rewrite_trusts_only_an_append() {
        use std::io::Read as _;
        let home = temp("ends");
        let path = home.join("f");
        std::fs::write(&path, "a\nb").unwrap();
        let mut seen = Seen { file: std::fs::File::open(&path).unwrap(), last: Vec::new(), total: 0 };
        seen.read_to_end(&mut Vec::new()).unwrap();
        assert_eq!((seen.still(3, false).unwrap(), seen.still(3, true).unwrap(), seen.still(2, false).unwrap()), (true, false, false));
        std::fs::write(&path, "a\nc").unwrap();
        assert!(!seen.still(3, false).unwrap(), "a same-length write in place");
        std::fs::write(&path, "a").unwrap();
        assert!(!seen.still(3, false).unwrap(), "cut shorter");
        let long = "x".repeat(3 * crate::follow::GUARD);
        std::fs::write(&path, format!("{long}\n")).unwrap();
        let mut seen = Seen { file: std::fs::File::open(&path).unwrap(), last: Vec::new(), total: 0 };
        let mut small = [0u8; 100];
        while seen.read(&mut small).unwrap() > 0 {}
        assert!(seen.last.len() <= 2 * crate::follow::GUARD && seen.still(seen.total, true).unwrap());
    }

    /// A writer that writes the file anew in place, longer, while the pass reads its last line: the
    /// rename would put the erase's copy of the old text over the new one. The pass starts again and the
    /// writer's text survives whole.
    #[test]
    fn a_rewrite_in_place_during_the_pass_survives_whole() {
        let home = temp("inplace");
        let path = home.join("f");
        std::fs::write(&path, "secret line\nkeep\n").unwrap();
        let new = "0123456789abcdef\nXYZ tail line\n";
        let mut once = true;
        let (count, len) = pass(&path, true, |line| {
            if line == b"keep" && std::mem::take(&mut once) {
                std::fs::write(&path, new).unwrap();
            }
            if line.starts_with(b"secret") { Edit::Drop } else { Edit::Keep }
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), new);
        assert_eq!((count, len), (Count::default(), new.len() as u64));
    }

    /// conscience.rs delivers a constraint under its own id: the judge's reasons, a hook's answer and an
    /// event about it name `c1`, never the lesson it was ratified from. Erasing the lesson erases `c1`
    /// too, the record lists it, and a constraint line of it received again is never delivered.
    #[test]
    fn a_constraint_of_an_erased_lesson_takes_its_judged_text() {
        let home = store("constraint");
        append(
            &home.join("outcomes.jsonl"),
            &[serde_json::json!({"kind": "asked_then_changed", "session": "s4", "lessons": ["c1", "c2"], "ms": 9, "repo": "app",
                "reasons": ["zebra77 left in the work", "c2 held"]})
            .to_string()],
        );
        put(&home.join("state").join("s4.ctx"), &["#borg-asked c1,c2 @0123456789ab".into(), "#borg-answer c1: zebra77 is still there".into()]);
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "queen_answered", "session": "s4", "ms": 9, "lessons": ["c1"], "text": "zebra77", "dur_ms": 4}).to_string()],
        );
        let p = plan(&home, &["Lsec"]);
        assert!(p.describe("default").join("\n").contains("constraints (ratified from these lessons, or asked for by their own id): c1"), "{p:?}");
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "zebra77"), Vec::<PathBuf>::new());
        let outcomes = std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap();
        assert!(outcomes.contains(r#""lessons":["c1","c2"],"ms":9"#) && outcomes.contains(r#""reasons":["","c2 held"]"#), "{outcomes}");
        assert_eq!(std::fs::read_to_string(home.join("state").join("s4.ctx")).unwrap(), "#borg-asked c1,c2 @0123456789ab\n");
        let rec = std::fs::read_to_string(home.join(FILE)).unwrap();
        let r = parse(rec.trim_end()).unwrap();
        assert_eq!(r.lessons.iter().map(|l| &**l).collect::<Vec<_>>(), ["Lsec", "c1"]);
        // Received again, under its own id, from a peer that kept it: never delivered.
        append(
            &home.join(crate::veto::FILE),
            &[serde_json::json!({"id": "c1", "text": "zebra77 again", "lesson": "Lother", "repo": "app", "ms": 8}).to_string()],
        );
        let loaded = crate::conscience::load_store_with(&home.join("lessons.jsonl"), None, crate::collective::aliases());
        let ids: Vec<String> = loaded.into_iter().map(|c| c.id).collect();
        assert!(!ids.contains(&"c1".to_string()) && ids.contains(&"c2".to_string()), "{ids:?}");
    }

    /// An import writes many episodes, and their corrections' events, in one session at one ms. Only
    /// the erased episodes' own events go (by their text, a rejected tool's included); the others stay.
    #[test]
    fn an_erased_episodes_events_go_and_its_batch_neighbours_stay() {
        let home = temp("batch");
        let gone = episode("Vwf_1#1", "s5", 5000, "the vault 4411 code was wrong");
        let tool = Episode { rejected_tool: Some("Bash".into()), ..episode("Vwf_1#2", "s5", 5000, "do not print the vault 4411 code") };
        let kept = episode("Vwf_1#3", "s5", 5000, KEEP);
        put(&home.join("lessons.jsonl"), &[lesson("Lgone", 1, "keep codes out of logs", &["Vwf_1#1", "Vwf_1#2"]), lesson("Lkept", 1, KEEP, &["Vwf_1#3"])]);
        put(&home.join("episodes.jsonl"), &[&gone, &tool, &kept].map(|e| serde_json::to_string(e).unwrap()));
        let event = |text: String| serde_json::json!({"kind": "correction", "session": "s5", "ms": 5000, "text": text, "why": "pushback"}).to_string();
        let excerpt = |e: &Episode| crate::stats::excerpt(&e.correction, crate::stats::FEED_CHARS);
        put(&home.join("stats").join("events.jsonl"), &[event(excerpt(&gone)), event(format!("Bash: {}", excerpt(&tool))), event(excerpt(&kept))]);
        apply(&home, &["Lgone"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "vault 4411"), Vec::<PathBuf>::new());
        let events = std::fs::read_to_string(home.join("stats").join("events.jsonl")).unwrap();
        // Every event stays, so the rollups keep their counts; only the erased episodes' text goes.
        assert_eq!(events.lines().collect::<Vec<_>>(), [event(String::new()), event(String::new()), event(excerpt(&kept))]);
    }

    /// A queen answer writes the lesson `queen-<decision key>` (queen.rs `answer`); its question's queue
    /// lines name only their `q` id and the key. Erasing the lesson removes them, and the events of the
    /// question (asked, answered, its lesson, the answer's stamp); another question stays.
    #[test]
    fn an_erased_queen_lesson_takes_its_question_and_answer() {
        let home = store("queen");
        let (key, qid, said, asked) = ("9f8e7d6c5b4a3921", "q9f8e7d6c", "use token hunter2xyz", "Which token for the zebra42 deploy?");
        let question = serde_json::json!({"id": qid, "decision_key": key, "kind": "open_decision", "question": asked, "options": ["a", said],
            "default": "a", "evidence": [], "session": "s4", "cwd": "", "repo": "app", "engineer": "ann@example.com", "ms": 10});
        let mut answered = question.clone();
        answered["answer"] = said.into();
        answered["answered_by"] = "ann@example.com".into();
        answered["answered_ms"] = 20.into();
        append(&home.join("queen").join("queue.jsonl"), &[question.to_string(), answered.to_string()]);
        let queen_lesson = serde_json::json!({"id": format!("queen-{key}"), "origin_ms": 20, "repo": "app",
            "question": format!("{asked} The engineer (ann@example.com) decided: \"{said}\""), "consequence": said, "episodes": [],
            "history": [], "version": 1, "decision_key": key, "decision_question": asked, "source": "queen"});
        append(&home.join("lessons.jsonl"), &[queen_lesson.to_string()]);
        let event =
            |kind: &str, ms: i64, text: String| serde_json::json!({"kind": kind, "session": "s4", "ms": ms, "lessons": [qid], "text": text}).to_string();
        let events = [
            event(crate::stats::QUEEN_QUEUED, 10, asked.into()),
            event(crate::stats::QUEEN_ANSWERED, 20, said.into()),
            event(crate::stats::LESSON_NEW, 20, asked.into()),
            serde_json::json!({"kind": crate::stats::QUEEN_NO, "session": "s4", "ms": 20, "text": format!("{qid} {said}")}).to_string(),
        ];
        append(&home.join("stats").join("events.jsonl"), &events);
        append(&home.join("stats").join("backfill.jsonl"), &events[..1]);
        let id = format!("queen-{key}");
        let shown = plan(&home, &[id.as_str()]).describe("default").join("\n");
        assert!(shown.contains("queen/queue.jsonl: remove 2 line(s)") && shown.contains("stats/backfill.jsonl: clear the text of 1 line(s)"), "{shown}");
        apply(&home, &[id.as_str()], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, "hunter2xyz"), Vec::<PathBuf>::new());
        assert_eq!(holding(&home, "zebra42"), Vec::<PathBuf>::new());
        assert!(std::fs::read_to_string(home.join("queen").join("queue.jsonl")).unwrap().contains(r#""id":"q1""#), "another question stays");
        assert!(holding(&home, SECRET).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lessons stay");
    }

    /// An erase that stops before the episode files (here the queue's rewrite fails) leaves their lines,
    /// which the state, presence and statistics passes match by: run again, it finds the words of a
    /// correction longer than the statistics' excerpt in a state file, a presence record and an event.
    #[test]
    fn an_erase_stopped_before_the_episode_files_finds_the_words_when_run_again() {
        let home = store("stopped");
        let long = format!("{SECRET} {}", "and then some more words ".repeat(10));
        assert!(long.chars().count() > crate::stats::FEED_CHARS);
        append(&home.join("episodes.jsonl"), &[serde_json::to_string(&episode("e4", "s4", 4000, &long)).unwrap()]);
        append(&home.join("lessons.jsonl"), &[lesson("Lsec", 3, "said again", &["e1", "e4"])]);
        put(&home.join("state").join("s4.prompts"), &[long.clone(), "ok".into()]);
        let presence = serde_json::json!({"session": "s4", "prompt": crate::presence::first_line(&long), "event": "prompt", "ms": 4000});
        put(&home.join("presence").join("s4.json"), &[presence.to_string()]);
        let excerpt = crate::stats::excerpt(&long, crate::stats::FEED_CHARS);
        assert_ne!(excerpt, long);
        append(
            &home.join("stats").join("events.jsonl"),
            &[serde_json::json!({"kind": "correction", "session": "s4", "ms": 4000, "text": excerpt, "why": "pushback"}).to_string()],
        );
        // A directory where the queue's temporary file goes: its rewrite fails, after the lessons'.
        let blocked = tmp_of(&home.join("queen").join("queue.jsonl"));
        std::fs::create_dir(&blocked).unwrap();
        assert!(apply(&home, &["Lsec"], "ann@example.com", 99).is_err());
        assert!(home.join(PENDING).exists() && !std::fs::read_to_string(home.join("lessons.jsonl")).unwrap().contains(SECRET));
        assert!(std::fs::read_to_string(home.join("episodes.jsonl")).unwrap().contains(SECRET), "the episode files wait until last");
        std::fs::remove_dir(&blocked).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 100).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert_eq!(holding(&home, "then some more"), Vec::<PathBuf>::new());
        assert_eq!(std::fs::read_to_string(home.join("state").join("s4.prompts")).unwrap(), "ok\n");
        assert!(!home.join(PENDING).exists());
    }

    /// An erase run again after its record's append was cut short (a full disk) leaves `erased.jsonl`
    /// ending in a fragment: the record goes on a line of its own, so every guard of the erase holds, and
    /// the fragment stays a line every reader skips.
    #[test]
    fn a_record_after_a_torn_last_line_goes_on_its_own_line() {
        let home = store("torn-record");
        let fragment = r#"{"kind":"erase","ms":5,"by":"a"#;
        std::fs::write(home.join(FILE), fragment).unwrap();
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        let erased = Erased::read(&home);
        assert!(erased.lessons.contains("Lsec") && erased.episodes.contains("e1"), "{erased:?}");
        let text = std::fs::read_to_string(home.join(FILE)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((lines.len(), lines[0]), (2, fragment));
        assert!(guard(lines[0]).is_none() && guard(lines[1]).is_some_and(|r| r.ms == 99));
        assert!(!home.join(PENDING).exists() && text.ends_with('\n'));
    }

    /// A copy of a file whose writers lock it (a mesh quarantine's `<log>.quarantine-tmp`) is rewritten
    /// under that file's lock; a copy of a file the erase holds, and a leftover, under none of their own.
    #[test]
    fn a_copy_is_rewritten_under_its_files_lock() {
        let home = temp("copy-lock");
        for name in ["constraints.jsonl.quarantine-tmp", "lessons.jsonl.bak-1", "constraints.jsonl.forget-tmp"] {
            put(&home.join(name), &["{}".into()]);
        }
        let ts = targets(&home);
        let lock_of = |name: &str| ts.iter().find(|t| t.path == home.join(name)).map(|t| t.lock_file().to_path_buf());
        assert_eq!(lock_of("constraints.jsonl.quarantine-tmp"), Some(home.join(crate::veto::FILE)));
        assert_eq!(lock_of("lessons.jsonl.bak-1"), Some(home.join("lessons.jsonl.bak-1")));
        assert_eq!(lock_of("constraints.jsonl.forget-tmp"), Some(home.join("constraints.jsonl.forget-tmp")));
    }

    /// A line torn by a crash or a full disk, or not UTF-8, that names an erased id goes: every reader
    /// skips it, and it holds the text.
    #[test]
    fn a_torn_line_naming_an_erased_id_goes() {
        let home = store("torn");
        let torn = format!(r#"{{"id":"Lsec","question":"{SECRET}"#);
        let mut lessons = std::fs::OpenOptions::new().append(true).open(home.join("lessons.jsonl")).unwrap();
        lessons.write_all(torn.as_bytes()).unwrap();
        drop(lessons);
        append(&home.join("stats").join("events.jsonl"), &[format!(r#"{{"kind":"note","lessons":["Lsec"],"text":"{SECRET}","#)]);
        append(
            &home.join("outcomes.jsonl"),
            &[format!(r#"{{"kind":"asked","lessons":["Lsec"],"reasons":["{SECRET}"]"#), r#"{"kind":"asked","lessons":["Lkeep"],"ms":7}"#.into()],
        );
        let mut bad = br#"{"id":"e1","correction":""#.to_vec();
        bad.extend_from_slice(&[0xff, b' ']);
        bad.extend_from_slice(SECRET.as_bytes());
        bad.extend_from_slice(b"\"}\n");
        let mut episodes = std::fs::OpenOptions::new().append(true).open(home.join("episodes.jsonl")).unwrap();
        episodes.write_all(&bad).unwrap();
        drop(episodes);
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        assert_eq!(holding(&home, SECRET), Vec::<PathBuf>::new());
        assert!(std::fs::read_to_string(home.join("outcomes.jsonl")).unwrap().contains(r#""lessons":["Lkeep"],"ms":7"#), "the lines after it stay");
        assert!(holding(&home, KEEP).iter().any(|p| p.ends_with("lessons.jsonl")), "the other lesson stays");
    }

    /// A summary a hook or `borg learn` folded from the outcome log before the erase, and saved after it
    /// without a lock, names the old log's file: it is never resumed, so later appends fold from the
    /// rewritten log's start, not from an offset of the old one.
    #[test]
    fn a_summary_saved_from_the_log_before_the_erase_is_never_resumed() {
        use crate::select::summary;
        let home = store("stale");
        let lessons = home.join("lessons.jsonl");
        let before = summary::load(&lessons);
        apply(&home, &["Lsec"], "ann@example.com", 99).unwrap();
        summary::save(&lessons, &before).unwrap();
        let later: Vec<String> = (0..40)
            .map(|i| serde_json::json!({"kind": "asked", "session": format!("s{i}"), "lessons": ["Lkeep"], "ms": 10 + i, "repo": "app"}).to_string())
            .collect();
        append(&home.join("outcomes.jsonl"), &later);
        let (loaded, whole) = (summary::load(&lessons), summary::rebuild(&lessons));
        assert_eq!(loaded.key(), whole.key());
        assert_eq!(loaded, whole);
    }
}
