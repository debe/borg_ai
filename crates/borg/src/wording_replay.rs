//! Tier 1 of the wording track (0 tokens): would the production ranking that delivered a lesson still
//! reach it if its question and consequence were a rewrite's? Pre-registered in the internal report
//! "wording", amendment 2026-12-08 (2), with the per-channel anchor and attempt 2's scoring of
//! amendment (4).
//!
//! For each labelled delivery after a store's cutoff (an `asked` record of a lesson with a rewrite,
//! joined by session, check and lesson to its final verdict as select/summary.rs `Label::yields_to`
//! folds them: `up` changed, ignored or consequence remains; `never` not arisen; unclear left out;
//! placebos never), the ranking that delivered it runs twice through the same code: once on the
//! lessons as they were (A) and once with every rewritten lesson's question and consequence swapped
//! in the loaded `Vec<Challenge>` (B), everything else identical.
//!
//! **What is replayed, per channel.**
//! - **early** (hook.rs `early`): `standing_pool` + `early_pool` (its `RELATIVE` bar), `explored`,
//!   `EARLY_CAP` and `render_early`'s character budget, over the state file (`.ctx`) cut before the
//!   delivery's `#borg-topic`/`#borg-early … @<check>` lines, the topics that `#borg-topic` line names,
//!   and the lessons the session had then (hook.rs `had_in`).
//! - **live, queued, stop** (hook.rs `check`, `pool`): the prefilter gate, `rank_raw`, `whole::eligible`,
//!   the shortlist (BM25's top `vectors::SHORTLIST` plus the vector hits the pool log flagged) and
//!   `whole::explore` at the logged budget and exploration share with the check's own tail seed (hook.rs
//!   `tail_seed`), over the state file cut before the check's `#borg-checking @<check>` line plus the
//!   judged message (`#borg-proposal`, hook.rs `proposal_of`). The pool log (pools.rs) anchors which
//!   checks are reproducible and names each eligible lesson's wording, weight and trust at the check.
//! - **Lessons as they were**: the store's lessons known before the check (conscience.rs
//!   `load_store_unweighted`), each at the version live then: the `asked` record's `ver`, else the
//!   pool log's `ver` (exact), else the only version, else the version pool-logged checks show on both
//!   sides of the moment (or the last one seen before it, the first one seen after it); none of these:
//!   unreproducible. A version is placed at the line of it that stood then (`Versions::line_at`, every
//!   field of that line, `at_version`): a facets line (facets.rs `fill`) repeats its version with the
//!   facets added, and only `facets.jsonl` beside the store dates it (lessons.jsonl lines carry no time
//!   of their own), so a check before the record ranks without those facets. A facets line no record
//!   dates (a peer's, synced; a store without the log) is taken, and the replayed checks that placed a
//!   lesson at one are counted (`Diagnostics::facets_undated`, `Scored::facets_undated`). Weights as of the check: memory.rs `derive` over the outcomes before it, with the
//!   session's draw; trust as the store gives it now. Then the systems gate, reach and absorbed filters
//!   as hook.rs `loaded` applies them, with the session's `.where` file.
//!
//! **Arm B** swaps a rewrite in only where the check read the wording it was written from (its `base`),
//! the rule the live arm applies: its question, its consequence and, when it gives them (attempt 2), its
//! facets, so the whole BM25 group moves. A delivery whose check read another (older) wording is stale
//! (amendment 3): B cannot show there, so it is left out of the primary and harm clauses and counted per
//! class (`Stale`); the fidelity anchor counts it. A rewritten lesson without a label at the check whose
//! version the replay cannot place is stale too: B never swaps it, and its reach never counts as moved.
//! It cannot place a version the pool row logged that the store does not hold (never replaced by a
//! derived one), nor, without a logged version, one `Versions::at` cannot derive (`World::derived`).
//!
//! **The cutoff** of a store is the one its open variants record (attempt 2's lines, variants.rs
//! `Line::before`, one per store; lines that differ, or one without it, are an error), so a rewrite is never scored on
//! deliveries whose reasons it read; a `--before` that differs is refused. Without variants: `--before`,
//! else the reword command's own default (variants.rs `split_of`). The readout's window is
//! `Window::after(cutoff)`.
//!
//! **Readout** (amendment (4): one anchor per channel). Read first: each channel's fidelity, the share
//! of its labelled deliveries A's replay reaches (unreproducible ones count as not reached), over the
//! stores pooled. A channel at `FIDELITY` or above is judged; one below it is reported, not judged.
//! Without a judged channel tier 1 is NOT RUN and neither the clauses nor the reports are given (not
//! printed; null in the JSON, where the stale counts and the moved reaches, judged-only, are 0). Then, over
//! the judged channels' deliveries only, reach(B) − reach(A) on `never` and on `up` (stale deliveries
//! left out), with a session bootstrap (`RESAMPLES`, `SEED`, stratified by store when pooled), and the
//! reaches B adds or drops for rewritten lessons in the same checks that carry no label there. Each
//! store's clauses read the pooled judged channels, so they sum to the pooled ones.
//!
//! **Channels per delivery.** One graded check logs its asks as `live` (or `stop`) and its free lessons
//! as `queued` under one check id (hook.rs), so a labelled delivery counts on its own record's channel.
//! An unlabelled reach has no channel of its own: it counts only at a check whose every logged channel
//! is judged (`all_judged`), in the readout's moved reaches and in `score` alike.
//!
//! **Reports** (amendment (4), never deciding, absent without a judged channel as the clauses are):
//! B − A per judged channel, B − A per rewrite direction (`Rewrite::direction`), and the level probe,
//! A never delivered early against A over the labelled early deliveries.
//!
//! **Attempt 2's scoring** (`score`, amendment (4)): the same replay over a training window
//! `[from, to)`, every labelled delivery in it replayed once with the stored wording for each channel's
//! fidelity (the judged channels), and per lesson of a candidate map: A (the stored wording: the base
//! the caller gives, `Probed::base`, its current wording; a delivery whose check read another, or one
//! the replay cannot place, is stale), each candidate swapped in for that lesson alone (its question,
//! facets and consequence; never two lessons' candidates in one ranking), and the level probe (the
//! stored wording, never delivered early). Stale deliveries are left out as in the readout; only judged
//! channels count, per delivery as in the readout. With it, the words a lesson's documents share with
//! the work its `up` deliveries matched (conscience.rs `matched_terms`).
//!
//! **Cost.** R outcome records, P pool-log lines, L lesson lines, C replayed checks: everything is read
//! and indexed once (O(R + P + L), the outcomes sorted by time once). Each replayed check then, in the
//! readout and in `score` alike, loads the store as of the check and places each lesson's version
//! (`World::at`: the lessons file parsed again, O(L)), derives its memory from the outcomes before it
//! (memory.rs `derive`, O(R + L)), and reads its session's state (O(context)).
//!
//! The readout then ranks each check once per arm, the whole pipeline each time (O(L log L + context):
//! BM25 tokenises the context, the ranking sorts). A pool check's A ranking is read by its fill and by
//! the diagnostics' eligible count (`pool_diagnostics`, which ranks nothing); each arm's prefilter gate
//! is one more BM25 over the turn. In all O(C · (L log L + R + context)), never per delivery pair.
//!
//! `score` is one sequential pass over the window's sessions, one session's files at a time. M_c is the
//! map's lessons at a check (labelled there, or eligible unlabelled), K the candidates per lesson. A
//! check without one ranks A once through the whole pipeline. A check with one first keeps what every
//! probe would compute again (`Follow`): the BM25 index of its lessons over its work text (and, for a
//! pool check, over its turn's, and each lesson's line cost), the names of the texts scopes are judged
//! against (the work text early; the scope text and the turn's work text for a pool check), and the
//! lessons' successors (trust.rs `successors`, which no wording changes), O(L + context) once; A is
//! ranked from them. A probe then recounts only the swapped lesson (O(its documents)) and swaps it back
//! the same way; its ranking (idf and scores over the counted query words, scope, the sort, the fill)
//! is O(L log L). Early, `standing_pool` and `early_pool_from` segment the check's few topic names
//! again per probe; nothing else is tokenised per probe. In all O(C · (L + R + context) + Σ M_c · K ·
//! L log L).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conscience::{self, Challenge};
use crate::jsonl::Text;
use crate::outcome::{self, Outcome};
use crate::select::summary::Label;

/// Method: the bootstrap's resamples, pre-registered (10,000).
pub const RESAMPLES: usize = 10_000;
/// Method: the bootstrap's seed, pre-registered (1).
pub const SEED: u64 = 1;
/// Pre-registered: the fidelity anchor below which tier 1 is NOT RUN.
pub const FIDELITY: f64 = 0.80;
/// Pre-registered: the harm bar, the lowest lower bound of reach(B) − reach(A) on `up` that passes.
pub const HARM: f64 = -0.10;

/// A rewrite of one lesson: the question and consequence B shows in place of the stored ones, and the
/// wording it was written from (`base`, `Challenge::ver`): B shows it only where the check read that
/// wording, the rule the live arm applies.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rewrite {
    pub question: String,
    pub consequence: String,
    pub base: String,
    /// The facets B shows in place of the stored ones (attempt 2 swaps the whole BM25 group); None keeps
    /// the stored facets (a rewrite built without facets; every open variant gives them).
    pub facets: Option<Vec<String>>,
    /// The chosen candidate's direction (variants.rs `Line::direction`); None for a rewrite built without one.
    /// The readout groups B − A by it (reported, never deciding).
    pub direction: Option<crate::variants::Direction>,
}

// ---- Attempt 2: scoring candidates in a training window (reports/wording.md, amendment (4)) ----

/// One candidate wording of a lesson: B's whole BM25 group (the question and its facets, conscience.rs
/// `documents`) and the consequence shown with it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Candidate {
    pub question: String,
    pub facets: Vec<String>,
    pub consequence: String,
}

/// A lesson to score: the wording its caller holds as stored (`base`, its `Challenge::ver`: a window
/// delivery whose check read another wording is stale), and its candidates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probed {
    pub base: String,
    pub candidates: Vec<Candidate>,
}

/// A training window: deliveries with `from_ms <= ms < to_ms` count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub from_ms: i64,
    pub to_ms: i64,
}

impl Window {
    /// The readout's window: every delivery after `cutoff_ms`, `(cutoff, ∞)`.
    #[must_use]
    pub fn after(cutoff_ms: i64) -> Window {
        Window { from_ms: cutoff_ms.saturating_add(1), to_ms: i64::MAX }
    }

    #[must_use]
    pub fn contains(self, ms: i64) -> bool {
        self.from_ms <= ms && ms < self.to_ms
    }
}

/// One wording's reach of a lesson's labelled deliveries on the judged channels (`Reach::a` is the
/// stored wording's, `Reach::b` this wording's), and the unlabelled reaches it adds and drops at the
/// replayed checks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Score {
    pub never: Reach,
    pub up: Reach,
    pub extra_b: usize,
    pub lost_b: usize,
}

/// One lesson in a training window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LessonScores {
    /// The stored wording the scores replace (`Probed::base`, as given); a check that read another
    /// wording is stale and left out, as in the readout.
    pub base: String,
    /// The stored wording alone (`b == a`): the evidence a choice has (no `up` → `no_evidence`).
    pub a: Score,
    /// Per candidate, in the order given.
    pub candidates: Vec<Score>,
    /// The level probe: the stored wording, never delivered early. Reported, never chosen.
    pub no_early: Score,
    /// The BM25 terms the lesson's documents (question, facets) share with the work text of its `up`
    /// deliveries in the window: the words a candidate must keep.
    pub matched: Vec<String>,
    /// Its labelled deliveries on judged channels whose check read another wording than `base`: left
    /// out of every score.
    pub stale: Stale,
}

/// A store's training window scored: each channel's fidelity under the stored wording, the channels
/// judged (fidelity ≥ `FIDELITY`), and the lessons asked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Scored {
    pub channels: Vec<ChannelRow>,
    pub judged: Vec<Channel>,
    pub lessons: BTreeMap<String, LessonScores>,
    /// The window's labelled deliveries (every lesson's) the replay could not run, by reason.
    pub unreproducible: BTreeMap<Unreproducible, usize>,
    /// Replayed checks that placed a lesson at a facets line no record dates (`Diagnostics::facets_undated`).
    pub facets_undated: usize,
}

/// Scores each lesson of `asked` (by id; an empty list scores the stored wording alone) on its labelled
/// deliveries in `window`, swapping only that lesson per candidate, A ranked once per check. A is the
/// wording the caller gives as stored (`Probed::base`): a delivery whose check read another wording, or
/// one the replay cannot place, is stale and left out of the scores. Every lesson's labelled deliveries
/// in the window give the channels' fidelity (the judged channels); a labelled delivery counts on its own
/// channel, an unlabelled reach only at a check whose every channel is judged. 0 model calls.
///
/// One pass over the window's sessions: O(C · (L + R + context) + Σ M_c · K · L log L) (module doc,
/// **Cost**).
///
/// # Errors
/// As `replay`.
pub fn score(home: &Path, window: Window, asked: &HashMap<String, Probed>) -> Result<Scored, ReplayError> {
    let lessons = home.join("lessons.jsonl");
    if !lessons.is_file() {
        return Err(ReplayError::NoStore(home.to_path_buf()));
    }
    let pools_text = read_or_empty(&crate::pools::path(home))?;
    let rows = rows(&pools_text);
    let (local, team) = outcome::team_parts(&lessons, outcome::on());
    let found = deliveries(&local, |_| true, window);
    let none = HashMap::new();
    let store = Store { name: "", home, rewrites: &none, cutoff_ms: window.from_ms };
    let world = World::new(&store, &rows, &local, team)?;
    let mut sc = Scoring::new(asked);
    let state = home.join("state");
    // One session's files at a time.
    for (session, checks) in by_session(&found) {
        let files = SessionFiles::read(&state, session)?;
        for ds in checks.values() {
            match &files {
                Some(f) => score_check(&world, &rows, f, ds, &mut sc),
                None => ds.iter().for_each(|d| sc.fid.miss(d, Unreproducible::NoState)),
            }
        }
    }
    Ok(sc.finish())
}

/// One store to replay: its directory, its rewrites by lesson id, and its cutoff (only deliveries
/// after it count).
#[derive(Debug, Clone, Copy)]
pub struct Store<'a> {
    pub name: &'a str,
    pub home: &'a Path,
    pub rewrites: &'a HashMap<String, Rewrite>,
    pub cutoff_ms: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("no lessons file in {0}")]
    NoStore(PathBuf),
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// How a delivery reached the drone (outcome.rs `channel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Early,
    Stop,
    Live,
    Queued,
}

impl Channel {
    fn of(channel: &str) -> Option<Channel> {
        match channel {
            "early" => Some(Channel::Early),
            "stop" => Some(Channel::Stop),
            "live" => Some(Channel::Live),
            "queued" => Some(Channel::Queued),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Channel::Early => "early",
            Channel::Stop => "stop",
            Channel::Live => "live",
            Channel::Queued => "queued",
        }
    }
}

/// A delivery's label: its point arose (`up`) or never came up (`never`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Up,
    Never,
}

/// The pre-registered decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    Pass,
    Fail,
    NotRun,
}

/// reach(B) − reach(A) over one class of labelled, reproducible deliveries, with its 95% interval.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diff {
    pub n: usize,
    pub sessions: usize,
    pub reach_a: f64,
    pub reach_b: f64,
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
}

/// One channel's fidelity: labelled deliveries, those the replay could run, those A's replay reached.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChannelRow {
    pub channel: Channel,
    pub labelled: usize,
    pub reproducible: usize,
    pub reached_a: usize,
    pub fidelity: f64,
}

/// The readout over some deliveries (one store's, or all stores' pooled).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Readout {
    pub labelled: usize,
    pub reached_a: usize,
    /// reached_a / labelled over every channel (reported; each channel is judged on its own); None
    /// without labelled deliveries.
    pub fidelity: Option<f64>,
    pub channels: Vec<ChannelRow>,
    /// The channels whose pooled fidelity reaches `FIDELITY` (amendment (4)): only their deliveries count
    /// in the clauses, the stale counts and the moved reaches; the others are reported, not judged.
    pub judged: Vec<Channel>,
    /// The primary and harm clauses; None when they cannot be computed or no channel is judged (nothing
    /// past the anchor is read).
    pub never: Option<Diff>,
    pub up: Option<Diff>,
    pub stale: Stale,
    /// Rewritten lessons without a label at a replayed check whose every channel is judged that B
    /// reaches and A does not, and the reverse.
    pub extra_b: usize,
    pub lost_b: usize,
    /// The reports amendment (4) pre-registered beside the clauses, never deciding, over the same units
    /// (stale ones left out); None without a judged channel, as the clauses. B − A per judged channel;
    /// B − A per rewrite direction (`Rewrite::direction`); and the level probe, A never delivered early
    /// against A over the labelled early deliveries (its B reaches none of them).
    pub by_channel: Option<Vec<ChannelDiff>>,
    pub by_direction: Option<Vec<DirectionDiff>>,
    pub level: Option<Classes>,
}

/// reach(B) − reach(A) on `never` and on `up` over some units (`Diff`; None without any).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Classes {
    pub never: Option<Diff>,
    pub up: Option<Diff>,
}

/// One judged channel's B − A (`Readout::by_channel`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChannelDiff {
    pub channel: Channel,
    #[serde(flatten)]
    pub diff: Classes,
}

/// One rewrite direction's B − A (`Readout::by_direction`); None: a rewrite without a direction.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DirectionDiff {
    pub direction: Option<crate::variants::Direction>,
    #[serde(flatten)]
    pub diff: Classes,
}

/// Where the replay departs from production, counted (`Diagnostics::rows` names each).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Diagnostics {
    /// Pool-logged checks replayed, and those whose A replay shows exactly the logged lessons.
    pub pool_checks: usize,
    pub pool_shown_same: usize,
    /// Pool checks whose A replay keeps fewer of the logged eligible lessons (dormancy as derived), and
    /// how many logged eligible lessons it drops in all.
    pub eligible_differs: usize,
    pub eligible_dropped: usize,
    /// Over the checks A's gate passes: the logged shown lessons, A's shown, and both.
    pub shown_logged: usize,
    pub shown_a: usize,
    pub shown_both: usize,
    /// Pool checks the A replay's prefilter gate skips although production ran them.
    pub gate_skips_a: usize,
    /// Pool checks without a `#borg-proposal` line: their message is missing from the work text.
    pub no_message: usize,
    /// Early deliveries whose logged `rel` A's replay computes within 0.01, of those with one.
    pub early_rel: usize,
    pub early_rel_same: usize,
    /// Replayed checks that placed a lesson at a facets line no record dates (`Versions`): a peer's
    /// synced facets, or a store without `facets.jsonl`. The replay takes the facets; the check may
    /// not have had them.
    pub facets_undated: usize,
}

/// Why a labelled delivery could not be replayed (`StoreReport::unreproducible`, `Scored::unreproducible`).
/// Its order is its name's (`name`), so the readout lists them as before they were typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unreproducible {
    /// The pool row logs a failed model call.
    FailedCall,
    /// The state file lacks the check's `#borg-early … @<check>` or `#borg-checking @<check>` line.
    NoMarker,
    /// No pool row logs the check.
    NoPoolRow,
    /// The session's state file is gone.
    NoState,
    /// No `#borg-topic` line precedes the early marker.
    NoTopic,
    /// The version the check read is not stored (or, early, cannot be placed).
    NoVersion,
    /// The pool row does not name the delivered lesson.
    NotInPool,
    /// The lessons as they were do not hold the delivered lesson.
    NotLoaded,
}

impl Unreproducible {
    /// The reason as the readout names it (its JSON key, snake case).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Unreproducible::FailedCall => "failed_call",
            Unreproducible::NoMarker => "no_marker",
            Unreproducible::NoPoolRow => "no_pool_row",
            Unreproducible::NoState => "no_state",
            Unreproducible::NoTopic => "no_topic",
            Unreproducible::NoVersion => "no_version",
            Unreproducible::NotInPool => "not_in_pool",
            Unreproducible::NotLoaded => "not_loaded",
        }
    }
}

impl fmt::Display for Unreproducible {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Reproducible labelled deliveries whose check read another wording of the lesson than the one its
/// rewrite was written from (amendment 3): B cannot show there, so they are left out of the primary and
/// harm clauses, and counted here per class. The fidelity anchor counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Stale {
    pub never: usize,
    pub up: usize,
}

/// One store's readout and what could not be replayed, by reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoreReport {
    pub name: String,
    pub cutoff_ms: i64,
    pub rewrites: usize,
    pub readout: Readout,
    pub unreproducible: BTreeMap<Unreproducible, usize>,
    pub diagnostics: Diagnostics,
    /// Per rewritten lesson, its replayed deliveries and moved reaches: the per-lesson view the
    /// pooled readout sums (exploratory; the verdict reads only the pooled clauses).
    pub lessons: BTreeMap<String, LessonRow>,
}

/// One lesson's replayed, non-stale labelled deliveries per class, and A's and B's reaches of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LessonRow {
    pub never: Reach,
    pub up: Reach,
    /// Unlabelled reaches B adds and drops at replayed checks.
    pub extra_b: usize,
    pub lost_b: usize,
}

/// Labelled deliveries of one class, and how many A and B reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Reach {
    pub n: usize,
    pub a: usize,
    pub b: usize,
    /// Deliveries A reaches and B does not, counted per delivery: a loss never hides behind a gain
    /// (`b - a` can be 0 with `lost` 1). "Loses no up delivery" is `up.lost == 0`.
    pub lost: usize,
    /// Deliveries B reaches and A does not.
    pub gained: usize,
}

/// The per-lesson rows of `t`'s units and moved reaches on the `judged` channels. O(units).
fn lesson_rows(t: &Tally, judged: &[Channel]) -> BTreeMap<String, LessonRow> {
    let mut rows: BTreeMap<String, LessonRow> = BTreeMap::new();
    for ((id, _), &(e, l)) in t.moved.iter().filter(|((_, chs), _)| all_judged(chs, judged)) {
        let row = rows.entry(id.clone()).or_default();
        (row.extra_b, row.lost_b) = (row.extra_b + e, row.lost_b + l);
    }
    for u in t.units.iter().filter(|u| u.ok && !u.stale && judged.contains(&u.channel)) {
        let Some(id) = t.lessons.get(u.lesson) else { continue };
        let row = rows.entry(id.clone()).or_default();
        let r = if u.class == Class::Up { &mut row.up } else { &mut row.never };
        r.count(u.a, u.b);
    }
    rows
}

/// The tier-1 readout: the stores, the pooled readout and the pre-registered verdict.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub stores: Vec<StoreReport>,
    pub pooled: Readout,
    pub verdict: Verdict,
    pub reason: String,
}

/// Tier 1 over one store (`replay_all` of it alone).
///
/// # Errors
/// `NoStore` without a lessons file in `home`; `Read` when a log exists but cannot be read.
pub fn replay(home: &Path, rewrites: &HashMap<String, Rewrite>, cutoff_ms: i64) -> Result<Report, ReplayError> {
    let name = home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    replay_all(&[Store { name: &name, home, rewrites, cutoff_ms }])
}

/// Tier 1 over `stores`, each with its own rewrites and cutoff, pooled as pre-registered.
///
/// # Errors
/// As `replay`, for the first store that fails.
pub fn replay_all(stores: &[Store]) -> Result<Report, ReplayError> {
    let mut tallies = Vec::with_capacity(stores.len());
    for s in stores {
        tallies.push(replay_store(s)?);
    }
    let strata: Vec<&[Unit]> = tallies.iter().map(|t| t.units.as_slice()).collect();
    // The anchor per channel, on the stores pooled: every store's clauses read the same channels.
    let judged = judged_of(&channel_rows(strata.iter().flat_map(|s| s.iter())));
    let (extra, lost) = tallies.iter().map(|t| t.extras_on(&judged)).fold((0, 0), |(e, l), (x, y)| (e + x, l + y));
    let mut pooled = readout(&strata, &judged, extra, lost);
    let (verdict, reason) = decide(&pooled);
    let mut reports: Vec<StoreReport> = stores.iter().zip(tallies).map(|(s, t)| store_report(s, t, &judged)).collect();
    // Without a judged channel nothing else is read, in the JSON as in the text.
    if judged.is_empty() {
        for r in std::iter::once(&mut pooled).chain(reports.iter_mut().map(|s| &mut s.readout)) {
            (r.never, r.up) = (None, None);
            (r.by_channel, r.by_direction, r.level) = (None, None, None);
        }
    }
    Ok(Report { stores: reports, pooled, verdict, reason })
}

/// One store's report from its replay, its clauses on the pooled `judged` channels.
fn store_report(s: &Store, t: Tally, judged: &[Channel]) -> StoreReport {
    let (extra, lost) = t.extras_on(judged);
    StoreReport {
        name: s.name.to_string(),
        cutoff_ms: s.cutoff_ms,
        rewrites: s.rewrites.len(),
        readout: readout(&[&t.units], judged, extra, lost),
        lessons: lesson_rows(&t, judged),
        unreproducible: t.missing,
        diagnostics: t.diagnostics,
    }
}

// ---- Labelled deliveries ----

/// One labelled delivery: a lesson of an `asked` record, its final class, and what the record logged.
#[derive(Debug, Clone)]
struct Delivery<'a> {
    session: &'a str,
    check: &'a str,
    lesson: &'a str,
    channel: Channel,
    class: Class,
    ms: i64,
    ver: Option<&'a str>,
    rel: Option<f64>,
}

/// A verdict kind's label (select/summary.rs folds the same kinds into the same labels).
fn label_of(kind: &str) -> Option<Label> {
    match kind {
        outcome::CHANGED => Some(Label::Changed),
        outcome::IGNORED => Some(Label::Ignored),
        outcome::UNCLEAR => Some(Label::Unclear),
        outcome::NOT_ARISEN => Some(Label::NotArisen),
        outcome::REMAINS => Some(Label::Remains),
        _ => None,
    }
}

fn class_of(label: Label) -> Option<Class> {
    match label {
        Label::Changed | Label::Ignored | Label::Remains => Some(Class::Up),
        Label::NotArisen => Some(Class::Never),
        Label::Open | Label::Unclear | Label::Censored => None,
    }
}

type Key<'a> = (&'a str, &'a str, &'a str);

/// Each (session, check, lesson)'s final label: its verdicts in log order, each replacing the last
/// when it `yields_to` it. Placebos and records without a check join nothing. O(R).
fn finals(local: &[Outcome]) -> HashMap<Key<'_>, Label> {
    let mut out: HashMap<Key, Label> = HashMap::new();
    for o in local.iter().filter(|o| o.channel != outcome::PLACEBO && !o.check.is_empty()) {
        let Some(next) = label_of(&o.kind) else { continue };
        for l in &o.lessons {
            let e = out.entry((o.session.as_str(), o.check.as_str(), l.as_str())).or_default();
            if e.yields_to(next) {
                *e = next;
            }
        }
    }
    out
}

/// The labelled deliveries in `window` of the lessons `wanted` takes, once per (session, check,
/// lesson), in log order. O(R).
fn deliveries<'a>(local: &'a [Outcome], wanted: impl Fn(&str) -> bool, window: Window) -> Vec<Delivery<'a>> {
    let finals = finals(local);
    let mut seen: HashSet<Key> = HashSet::new();
    let mut out = Vec::new();
    for o in local.iter().filter(|o| o.kind == outcome::ASKED && window.contains(o.ms)) {
        let Some(channel) = Channel::of(&o.channel) else { continue };
        for (i, l) in o.lessons.iter().enumerate() {
            let key = (o.session.as_str(), o.check.as_str(), l.as_str());
            if !wanted(l) || !seen.insert(key) {
                continue;
            }
            let Some(class) = finals.get(&key).copied().and_then(class_of) else { continue };
            let ver = o.ver.get(i).map(String::as_str).filter(|v| !v.is_empty());
            out.push(Delivery { session: key.0, check: key.1, lesson: key.2, channel, class, ms: o.ms, ver, rel: o.rel.get(i).copied() });
        }
    }
    out
}

// ---- The pool log, borrowed ----

/// The fields of a pools.jsonl line (pools.rs `Pooled`) the replay reads, borrowed from the line.
#[derive(Debug, Deserialize)]
struct PoolRow<'a> {
    #[serde(borrow)]
    check: Text<'a>,
    ms: i64,
    #[serde(default)]
    failed: bool,
    budget: usize,
    s: f64,
    #[serde(borrow)]
    ids: Vec<Text<'a>>,
    #[serde(borrow)]
    ver: Vec<Text<'a>>,
    role: Vec<u8>,
    w: Vec<f64>,
    trust: Vec<f64>,
    flags: Vec<u8>,
}

/// The pool log's lines by check (the last line of a check wins). O(P).
fn rows(text: &str) -> HashMap<&str, PoolRow<'_>> {
    let mut out = HashMap::new();
    for line in text.lines() {
        if let Ok(r) = serde_json::from_str::<PoolRow>(line) {
            let check: &str = match &r.check.0 {
                std::borrow::Cow::Borrowed(c) => c,
                std::borrow::Cow::Owned(_) => continue,
            };
            out.insert(check, r);
        }
    }
    out
}

fn read_or_empty(path: &Path) -> Result<String, ReplayError> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(ReplayError::Read { path: path.to_path_buf(), source }),
    }
}

// ---- Lesson versions ----

/// Since when a stored line of a version stood, as far as the store says. A facets line (facets.rs
/// `fill`, run by `borg learn` and `borg facets --apply`) repeats its lesson's id and version with the
/// facets added, so it has the same `Challenge::ver`: only `facets.jsonl` beside the lessons (facets.rs
/// `Generated`: id, version, ms) dates it. lessons.jsonl lines carry no time of their own (`origin_ms`
/// is the lesson's), and a facets line synced from a peer has no record here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Since {
    /// The first line of its version, or one that adds no facets to the line before it.
    Always,
    /// A line that adds facets, written at this ms (the first record of its id and version).
    At(i64),
    /// A line that adds facets that no record dates.
    Undated,
}

/// One stored line of a version, and since when it stood.
struct Stored {
    c: Challenge,
    since: Since,
}

/// The stored line of a version a check read (`Versions::line_at`), and whether its facets are
/// undated (`Since::Undated`): the replay takes it, the diagnostics count it.
#[derive(Clone, Copy)]
struct Placed<'v> {
    c: &'v Challenge,
    undated: bool,
}

/// Every stored version of every lesson (lessons and personal lines, by `Challenge::ver`), and the
/// versions the pool log saw when.
#[derive(Default)]
struct Versions<'a> {
    /// Per version, its stored lines that differ in facets from the line before, in line order (a line
    /// with the same facets replaces the one before it: the latest line of a version wins, as loaded).
    by_ver: HashMap<String, Vec<Stored>>,
    /// Per id, its distinct versions in line order (the last is the latest).
    lines: HashMap<String, Vec<String>>,
    /// Per id, (ms, ver) of each pool-logged check that showed it, by ms.
    seen: HashMap<&'a str, Vec<(i64, &'a str)>>,
    /// When each (id, version)'s facets were written (`facets.jsonl`, the first record).
    facets_ms: HashMap<(String, u32), i64>,
}

impl<'a> Versions<'a> {
    fn read(home: &Path, rows: &'a HashMap<&'a str, PoolRow<'a>>) -> Result<Versions<'a>, ReplayError> {
        let mut v = Versions::default();
        let lessons = home.join("lessons.jsonl");
        for line in read_or_empty(&crate::facets::beside(&lessons))?.lines() {
            if let Ok(g) = serde_json::from_str::<crate::facets::Generated>(line) {
                let e = v.facets_ms.entry((g.id, g.version)).or_insert(g.ms);
                *e = (*e).min(g.ms);
            }
        }
        for path in [lessons, crate::reach::personal_path(home)] {
            let text = read_or_empty(&path)?;
            for line in text.lines() {
                v.add(line);
            }
        }
        for r in rows.values() {
            for (id, ver) in r.ids.iter().zip(&r.ver) {
                v.seen.entry(&**id).or_default().push((r.ms, &**ver));
            }
        }
        for s in v.seen.values_mut() {
            s.sort_unstable();
        }
        Ok(v)
    }

    fn add(&mut self, line: &str) {
        let Ok(mut c) = serde_json::from_str::<Challenge>(line) else { return };
        c.area = crate::trust::area(&c.area).into();
        let ver = c.ver();
        let vers = self.lines.entry(c.id.clone()).or_default();
        if !vers.contains(&ver) {
            vers.push(ver.clone());
        }
        let stored = self.by_ver.entry(ver).or_default();
        match stored.last_mut() {
            Some(last) if last.c.facets == c.facets => last.c = c,
            Some(_) if !c.facets.is_empty() => {
                let since = self.facets_ms.get(&(c.id.clone(), c.version)).map_or(Since::Undated, |&ms| Since::At(ms));
                stored.push(Stored { c, since });
            }
            _ => stored.push(Stored { c, since: Since::Always }),
        }
    }

    /// The latest stored line of version `ver`: whether the store holds it.
    fn of(&self, ver: &str) -> Option<&Challenge> {
        self.by_ver.get(ver)?.last().map(|s| &s.c)
    }

    /// The stored line of version `ver` a check at `t` read: its latest line that stood then (a facets
    /// line written after `t` had not; an undated one is taken, and marked). O(lines of the version).
    fn line_at(&self, ver: &str, t: i64) -> Option<Placed<'_>> {
        self.by_ver.get(ver)?.iter().rev().find_map(|s| match s.since {
            Since::Always => Some(Placed { c: &s.c, undated: false }),
            Since::At(ms) => (ms <= t).then_some(Placed { c: &s.c, undated: false }),
            Since::Undated => Some(Placed { c: &s.c, undated: true }),
        })
    }

    /// The version of `id` live at `t`, when derivable (module doc), at its line then (`line_at`).
    fn at(&self, id: &str, t: i64) -> Option<Placed<'_>> {
        let vers = self.lines.get(id)?;
        if let [only] = vers.as_slice() {
            return self.line_at(only, t);
        }
        let seen = self.seen.get(id)?;
        let i = seen.partition_point(|(ms, _)| *ms <= t);
        let before = i.checked_sub(1).and_then(|j| seen.get(j)).map(|s| s.1);
        let after = seen.get(i).map(|s| s.1);
        let pick = match (before, after) {
            (Some(b), Some(a)) if b == a => b,
            (Some(b), _) if vers.last().is_some_and(|l| l == b) => b,
            (_, Some(a)) if vers.first().is_some_and(|f| f == a) => a,
            _ => return None,
        };
        self.line_at(pick, t)
    }
}

/// `c` with the wording of stored line `v` (same id): its question, situations, consequence, facets,
/// scope, overrides and version, always copied, so `c.ver()` is `v.ver()` and `c`'s facets are the
/// line's. The other fields a merge can change (engineers, supersedes, area, reach, repo) are taken as
/// now, in both arms alike: they lower fidelity, never B − A.
fn at_version(c: &mut Challenge, v: &Challenge) {
    c.question.clone_from(&v.question);
    c.situations.clone_from(&v.situations);
    c.consequence.clone_from(&v.consequence);
    c.facets.clone_from(&v.facets);
    c.scope.clone_from(&v.scope);
    c.overrides.clone_from(&v.overrides);
    c.version = v.version;
}

/// `c` placed at stored line `v` (`at_version`), `undated` following whether its facets are undated.
fn place_at(c: &mut Challenge, v: Placed, undated: &mut HashSet<String>) {
    at_version(c, v.c);
    if v.undated {
        undated.insert(c.id.clone());
    } else {
        undated.remove(&c.id);
    }
}

/// Whether a lesson of `cs` is at an undated facets line (`undated`, as `place_at` left it): the check
/// counts in `Diagnostics::facets_undated`.
fn any_undated(cs: &[Challenge], undated: &HashSet<String>) -> bool {
    !undated.is_empty() && cs.iter().any(|c| undated.contains(&c.id))
}

/// `cs` with every rewritten lesson's question and consequence (and facets, when the rewrite gives
/// them) swapped in (arm B), as a live arm would swap them in the loaded lessons; everything else
/// identical. Swapped iff the lesson is at the wording its rewrite was written from (`c.ver() == base`),
/// the live arm's rule, and the replay places the version the check read (`placed`): where the check
/// read another version, or one the replay cannot place, B keeps it (`Stale`).
fn swapped(cs: &[Challenge], rewrites: &HashMap<String, Rewrite>, placed: impl Fn(&Challenge) -> bool) -> Vec<Challenge> {
    cs.iter()
        .map(|c| match rewrites.get(&c.id) {
            Some(r) if c.ver() == r.base && placed(c) => Challenge {
                question: r.question.clone(),
                consequence: r.consequence.clone(),
                facets: r.facets.clone().unwrap_or_else(|| c.facets.clone()),
                ..c.clone()
            },
            _ => c.clone(),
        })
        .collect()
}

/// Puts `cand`'s wording (question, facets, consequence) into `c` and returns the wording it replaced:
/// a candidate swapped in place and swapped back, one lesson at a time. O(1).
fn swap_in(c: &mut Challenge, cand: Candidate) -> Candidate {
    Candidate {
        question: std::mem::replace(&mut c.question, cand.question),
        facets: std::mem::replace(&mut c.facets, cand.facets),
        consequence: std::mem::replace(&mut c.consequence, cand.consequence),
    }
}

// ---- A session's files ----

/// A session's state files in the store's `state/` directory (hook.rs `state_file_in`).
#[derive(Default)]
struct SessionFiles {
    ctx: String,
    edits: String,
    place: String,
}

impl SessionFiles {
    /// The session's files; None without its state file (`no_state`). A missing `.edits` or `.where`
    /// file reads as empty.
    ///
    /// # Errors
    /// `Read` when a file exists but cannot be read.
    fn read(state: &Path, session: &str) -> Result<Option<SessionFiles>, ReplayError> {
        let ctx = crate::hook::state_file_in(state, session);
        let text = match std::fs::read_to_string(&ctx) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(ReplayError::Read { path: ctx, source }),
        };
        let edits = read_or_empty(&ctx.with_extension("edits"))?;
        let place = read_or_empty(&ctx.with_extension("where"))?;
        Ok(Some(SessionFiles { ctx: text, edits, place }))
    }
}

/// The byte offset where the line `line` starts in `text` (a whole line, newline-terminated).
fn line_at(text: &str, line: &str) -> Option<usize> {
    let whole = format!("{line}\n");
    if text.starts_with(&whole) {
        return Some(0);
    }
    text.find(&format!("\n{whole}")).map(|at| at + 1)
}

/// The start of the last line before byte `at`, and that line.
fn line_before(text: &str, at: usize) -> Option<(usize, &str)> {
    let head = text.get(..at)?.strip_suffix('\n')?;
    let start = head.rfind('\n').map_or(0, |i| i + 1);
    Some((start, head.get(start..)?))
}

/// An early delivery's inputs from its session's state: the state before its `#borg-topic` and
/// `#borg-early … @<check>` lines, and the topics the `#borg-topic` line names.
fn early_inputs<'s>(ctx: &'s str, check: &str) -> Result<(&'s str, Vec<String>), Unreproducible> {
    let tag = format!(" @{check}\n");
    let end = ctx.find(&tag).ok_or(Unreproducible::NoMarker)?;
    let start = ctx.get(..end).and_then(|h| h.rfind('\n')).map_or(0, |i| i + 1);
    if !ctx.get(start..).is_some_and(|l| l.starts_with("#borg-early ")) {
        return Err(Unreproducible::NoMarker);
    }
    let (at, topics) = line_before(ctx, start).and_then(|(at, l)| Some((at, l.strip_prefix("#borg-topic ")?))).ok_or(Unreproducible::NoTopic)?;
    let topics = topics.split(',').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
    Ok((ctx.get(..at).unwrap_or_default(), topics))
}

// ---- The store at a moment ----

/// What every check of a store reads: its lessons, their versions, its outcomes by ms, the trust and
/// corrections of its lessons, each graded check's stop, and the channels each check delivered on.
struct World<'a> {
    store: &'a Store<'a>,
    lessons: PathBuf,
    versions: Versions<'a>,
    view: Vec<Outcome>,
    trust: HashMap<String, f64>,
    corrections: HashMap<String, String>,
    stops: HashMap<&'a str, i64>,
    /// Per check, the channels its `asked` records logged (labelled or not), in channel order: one
    /// graded check asks (`live`, `stop`) and hands lessons over free (`queued`) under one check id.
    channels: HashMap<&'a str, Vec<Channel>>,
}

impl<'a> World<'a> {
    fn new(store: &'a Store<'a>, rows: &'a HashMap<&'a str, PoolRow<'a>>, local: &'a [Outcome], team: Vec<Outcome>) -> Result<World<'a>, ReplayError> {
        let lessons = store.home.join("lessons.jsonl");
        let mut view: Vec<Outcome> = local.iter().cloned().chain(team).collect();
        view.sort_by_key(|o| o.ms);
        let mut now = conscience::load_store_with(&lessons, None, crate::collective::aliases());
        let trust = now.iter().map(|c| (c.id.clone(), c.trust)).collect();
        conscience::with_corrections(&lessons, &mut now);
        let corrections = now.into_iter().filter(|c| !c.correction.is_empty()).map(|c| (c.id, c.correction)).collect();
        let stops = local
            .iter()
            .filter(|o| o.kind == outcome::GRADED && !o.check.is_empty())
            .map(|o| (o.check.as_str(), o.ms.saturating_sub(i64::try_from(o.dur_ms).unwrap_or(0))))
            .collect();
        let mut channels: HashMap<&str, Vec<Channel>> = HashMap::new();
        for o in local.iter().filter(|o| o.kind == outcome::ASKED && !o.check.is_empty()) {
            if let Some(ch) = Channel::of(&o.channel) {
                let at = channels.entry(o.check.as_str()).or_default();
                if let Err(i) = at.binary_search(&ch) {
                    at.insert(i, ch);
                }
            }
        }
        Ok(World { store, versions: Versions::read(store.home, rows)?, lessons, view, trust, corrections, stops, channels })
    }

    /// The channels check `check` logged deliveries on; `first`'s alone when it logged none.
    fn channels_of(&self, check: &str, first: Channel) -> Vec<Channel> {
        self.channels.get(check).cloned().unwrap_or_else(|| vec![first])
    }

    /// Whether the replay knows which version of lesson `id` a check at `t` read: the version the pool
    /// row logged (`logged`) when it logged one, which must be stored; else the one `Versions::at`
    /// derives. A logged version the store does not hold is never replaced by a derived one: the check
    /// read a wording the replay does not have. A lesson it cannot place counts as stale, never as current.
    fn derived(&self, id: &str, t: i64, logged: Option<&str>) -> bool {
        match logged {
            Some(v) => self.versions.of(v).is_some(),
            None => self.versions.at(id, t).is_some(),
        }
    }

    /// The lessons a session of the store was given at `t` (hook.rs `loaded`, as of then), each it can
    /// place at its line then (`Versions::at`), and the ids of those placed at an undated facets line.
    fn at(&self, session: &str, place: &str, t: i64) -> (Vec<Challenge>, HashSet<String>) {
        let mut all = conscience::load_store_unweighted(&self.lessons, Some(t));
        let mut undated = HashSet::new();
        for c in &mut all {
            if let Some(v) = self.versions.at(&c.id, t) {
                place_at(c, v, &mut undated);
            }
        }
        let repos = crate::systems::work_repos(place);
        if crate::systems::on() {
            crate::systems::gate(&mut all, &repos);
        }
        all.retain(|c| crate::reach::deliverable(c, &repos));
        let _withheld = crate::absorb::withhold_beside(&self.lessons, &mut all, Some(t));
        self.weigh(&mut all, session, t);
        (all, undated)
    }

    /// Each lesson's memory as of `t` for `session` (conscience.rs `load_as`), its trust as now.
    fn weigh(&self, all: &mut [Challenge], session: &str, t: i64) {
        let upto = self.view.partition_point(|o| o.ms < t);
        let memory = crate::memory::derive(self.view.get(..upto).unwrap_or_default(), all, Some(session));
        for c in all.iter_mut() {
            if let Some(m) = memory.get(&c.id) {
                c.weight = m.weight(&c.id, None);
                c.explore = if c.weight > 0.0 { m.weight(&c.id, Some(session)) / c.weight } else { 1.0 };
                c.belief = (m.alpha(), m.beta());
                c.dormant = m.dormant;
                c.consolidated = m.consolidated;
                c.activation = m.activation;
            }
            c.trust = self.trust.get(&c.id).copied().unwrap_or(crate::trust::NEUTRAL);
        }
    }

    /// The direction of lesson `id`'s rewrite (`Rewrite::direction`).
    fn direction(&self, id: &str) -> Option<crate::variants::Direction> {
        self.store.rewrites.get(id).and_then(|r| r.direction)
    }

    /// Whether the check read lesson `id` at another wording (`ver`) than its rewrite's base (`Stale`).
    fn stale(&self, id: &str, ver: &str) -> bool {
        self.store.rewrites.get(id).is_some_and(|r| r.base != ver)
    }
}

// ---- Tally ----

/// One labelled delivery's replay: reproducible or not, and whether each arm reached it.
#[derive(Debug, Clone)]
struct Unit {
    session: usize,
    /// The lesson's index in `Tally::lessons`.
    lesson: usize,
    channel: Channel,
    class: Class,
    ok: bool,
    /// The check read another wording than the rewrite's base (`Stale`).
    stale: bool,
    a: bool,
    b: bool,
    /// The direction of the lesson's rewrite (`Rewrite::direction`; None in `score` and for a rewrite without one).
    direction: Option<crate::variants::Direction>,
}

#[derive(Default)]
struct Tally {
    units: Vec<Unit>,
    sessions: HashMap<String, usize>,
    /// The lesson ids units name, by index.
    lessons: Vec<String>,
    lesson_at: HashMap<String, usize>,
    /// Per lesson id and the channels of the check (every channel it logged), the unlabelled reaches B
    /// adds and drops (`extras`): an unlabelled reach has no channel of its own.
    moved: BTreeMap<(String, Vec<Channel>), (usize, usize)>,
    missing: BTreeMap<Unreproducible, usize>,
    diagnostics: Diagnostics,
}

impl Tally {
    fn session(&mut self, s: &str) -> usize {
        let n = self.sessions.len();
        *self.sessions.entry(s.to_string()).or_insert(n)
    }

    fn lesson(&mut self, id: &str) -> usize {
        if let Some(&i) = self.lesson_at.get(id) {
            return i;
        }
        self.lessons.push(id.to_string());
        self.lesson_at.insert(id.to_string(), self.lessons.len() - 1);
        self.lessons.len() - 1
    }

    fn miss(&mut self, d: &Delivery, why: Unreproducible) {
        *self.missing.entry(why).or_default() += 1;
        let session = self.session(d.session);
        let lesson = self.lesson(d.lesson);
        self.units.push(Unit { session, lesson, channel: d.channel, class: d.class, ok: false, stale: false, a: false, b: false, direction: None });
    }

    fn reached(&mut self, d: &Delivery, stale: bool, a: bool, b: bool, direction: Option<crate::variants::Direction>) {
        let session = self.session(d.session);
        let lesson = self.lesson(d.lesson);
        self.units.push(Unit { session, lesson, channel: d.channel, class: d.class, ok: true, stale, a, b, direction });
    }

    /// The reaches B adds or drops among `candidates` (rewritten lessons without a label here) at a
    /// check that logged `checked`.
    fn extras<'c>(&mut self, checked: &[Channel], candidates: impl Iterator<Item = &'c str>, a: &HashSet<String>, b: &HashSet<String>) {
        for id in candidates {
            let (added, dropped) = (!a.contains(id) && b.contains(id), a.contains(id) && !b.contains(id));
            if added || dropped {
                let e = self.moved.entry((id.to_string(), checked.to_vec())).or_default();
                (e.0, e.1) = (e.0 + usize::from(added), e.1 + usize::from(dropped));
            }
        }
    }

    /// The reaches B adds and drops at checks whose every channel is judged. O(moved).
    fn extras_on(&self, judged: &[Channel]) -> (usize, usize) {
        self.moved.iter().filter(|((_, chs), _)| all_judged(chs, judged)).fold((0, 0), |(e, l), (_, &(x, y))| (e + x, l + y))
    }
}

// ---- One store ----

/// One store's replay of its rewritten lessons' labelled deliveries after its cutoff.
fn replay_store(s: &Store) -> Result<Tally, ReplayError> {
    let lessons = s.home.join("lessons.jsonl");
    if !lessons.is_file() {
        return Err(ReplayError::NoStore(s.home.to_path_buf()));
    }
    let pools_text = read_or_empty(&crate::pools::path(s.home))?;
    let rows = rows(&pools_text);
    let (local, team) = outcome::team_parts(&lessons, outcome::on());
    let found = deliveries(&local, |id| s.rewrites.contains_key(id), Window::after(s.cutoff_ms));
    let world = World::new(s, &rows, &local, team)?;
    let mut tally = Tally::default();
    let state = s.home.join("state");
    for (session, checks) in by_session(&found) {
        let files = SessionFiles::read(&state, session)?;
        for ds in checks.values() {
            match &files {
                Some(f) => replay_check(&world, &rows, f, ds, &mut tally),
                None => ds.iter().for_each(|d| tally.miss(d, Unreproducible::NoState)),
            }
        }
    }
    Ok(tally)
}

type Grouped<'d, 'a> = BTreeMap<&'a str, BTreeMap<&'a str, Vec<&'d Delivery<'a>>>>;

/// Deliveries by session, then check (one replay per check). O(D log D).
fn by_session<'d, 'a>(found: &'d [Delivery<'a>]) -> Grouped<'d, 'a> {
    let mut out: Grouped = BTreeMap::new();
    for d in found {
        out.entry(d.session).or_default().entry(d.check).or_default().push(d);
    }
    out
}

/// How a check is replayed: early (None) or from its pool row; Err when it cannot be.
fn route<'r, 'a>(rows: &'r HashMap<&'a str, PoolRow<'a>>, first: &Delivery) -> Result<Option<&'r PoolRow<'a>>, Unreproducible> {
    if first.channel == Channel::Early {
        return Ok(None);
    }
    match rows.get(first.check) {
        Some(row) if !row.failed => Ok(Some(row)),
        Some(_) => Err(Unreproducible::FailedCall),
        None => Err(Unreproducible::NoPoolRow),
    }
}

fn replay_check(world: &World, rows: &HashMap<&str, PoolRow>, f: &SessionFiles, ds: &[&Delivery], tally: &mut Tally) {
    let Some(first) = ds.first() else { return };
    let result = route(rows, first).and_then(|row| match row {
        None => early_check(world, f, ds, tally),
        Some(row) => pool_check(world, row, f, ds, tally),
    });
    if let Err(why) = result {
        ds.iter().for_each(|d| tally.miss(d, why));
    }
}

// ---- Early ----

/// What an early delivery at `context` on `topics` delivers of `cs` (hook.rs `early`): standing
/// lessons on a topic, then `early_pool`, by `explored`, at most `EARLY_CAP`, what `render_early` shows
/// under the plain topics' header (a standing lesson's own scopes, which the hook adds to it, are not
/// in the state file: neither replayed store holds a constraint).
fn early_delivered(cs: &[Challenge], context: &str, topics: &[String], done: &HashSet<&str>) -> HashSet<String> {
    early_delivered_from(cs, &conscience::rank(cs, &conscience::work_text(context)), topics, done)
}

/// `early_delivered` from the ranking of `cs` over the context's work text (`ranked`, `conscience::rank`).
fn early_delivered_from(cs: &[Challenge], ranked: &[(f64, &Challenge)], topics: &[String], done: &HashSet<&str>) -> HashSet<String> {
    let mut pool = conscience::standing_pool(cs, topics, done);
    pool.extend(conscience::early_pool_from(ranked, topics, done));
    let selected: Vec<&Challenge> = conscience::explored(pool.iter().copied()).into_iter().take(conscience::EARLY_CAP).collect();
    let n = conscience::render_early(&selected, topics).map_or(0, |(_, n)| n);
    selected.iter().take(n).map(|c| c.id.clone()).collect()
}

/// A delivered lesson's score over the best on-topic match (hook.rs `early_rel`), rounded as logged,
/// from the ranking of the lessons over the context's work text (`ranked`, `conscience::rank`).
fn early_rel(ranked: &[(f64, &Challenge)], topics: &[String], id: &str) -> Option<f64> {
    let &(top, _) = conscience::early_pool_from(ranked, topics, &HashSet::new()).first()?;
    let score = ranked.iter().find(|(_, c)| c.id == id).map_or(0.0, |(s, _)| *s);
    Some(outcome::round_p(score / top))
}

/// The deliveries of an early check at `t` whose lesson is loaded in `cs` at a known version (the
/// record's, else the one live then), each lesson set to its line then (`place_at`), with that version;
/// the others missed in `tally`.
fn early_versions<'d, 'a>(
    world: &World,
    cs: &mut [Challenge],
    undated: &mut HashSet<String>,
    t: i64,
    ds: &[&'d Delivery<'a>],
    tally: &mut Tally,
) -> Vec<(&'d Delivery<'a>, String)> {
    let mut live = Vec::with_capacity(ds.len());
    for &d in ds {
        // A logged version the store does not hold is never replaced by a derived one (`World::derived`).
        let v = match d.ver {
            Some(v) => world.versions.line_at(v, t),
            None => world.versions.at(d.lesson, t),
        };
        match (v, cs.iter_mut().find(|c| c.id == d.lesson)) {
            (Some(v), Some(c)) => {
                place_at(c, v, undated);
                live.push((d, v.c.ver()));
            }
            (None, _) => tally.miss(d, Unreproducible::NoVersion),
            (_, None) => tally.miss(d, Unreproducible::NotLoaded),
        }
    }
    live
}

fn early_check(world: &World, f: &SessionFiles, ds: &[&Delivery], tally: &mut Tally) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let (context, topics) = early_inputs(&f.ctx, first.check)?;
    let (mut cs, mut undated) = world.at(first.session, &f.place, first.ms);
    let live: Vec<(&Delivery, bool)> =
        early_versions(world, &mut cs, &mut undated, first.ms, ds, tally).into_iter().map(|(d, v)| (d, world.stale(d.lesson, &v))).collect();
    tally.diagnostics.facets_undated += usize::from(any_undated(&cs, &undated));
    let done = crate::hook::had_in(context);
    // A labelled lesson is at its delivery's version; another the replay must place (else it is stale).
    let at_version: HashSet<&str> = live.iter().map(|(d, _)| d.lesson).collect();
    let placed = |c: &Challenge| at_version.contains(c.id.as_str()) || world.derived(&c.id, first.ms, None);
    let b_cs = swapped(&cs, world.store.rewrites, placed);
    // A's ranking, read once by its delivery and by each delivery's `rel`.
    let ranked = conscience::rank(&cs, &conscience::work_text(context));
    let (a, b) = (early_delivered_from(&cs, &ranked, &topics, &done), early_delivered(&b_cs, context, &topics, &done));
    for &(d, stale) in &live {
        if let Some(logged) = d.rel {
            tally.diagnostics.early_rel += 1;
            tally.diagnostics.early_rel_same += usize::from(early_rel(&ranked, &topics, d.lesson).is_some_and(|r| (r - logged).abs() <= 0.01));
        }
        tally.reached(d, stale, a.contains(d.lesson), b.contains(d.lesson), world.direction(d.lesson));
    }
    let labelled: HashSet<&str> = ds.iter().map(|d| d.lesson).collect();
    let unplaced: HashSet<&str> = cs.iter().filter(|c| !placed(c)).map(|c| c.id.as_str()).collect();
    let candidates: Vec<&str> =
        a.union(&b).map(String::as_str).filter(|id| world.store.rewrites.contains_key(*id) && !labelled.contains(id) && !unplaced.contains(id)).collect();
    tally.extras(&world.channels_of(first.check, Channel::Early), candidates.into_iter(), &a, &b);
    Ok(())
}

// ---- Pool checks (live, queued, stop) ----

/// What one pool-logged check read: its lessons (the askable ones, the eligible at their logged
/// wording, weight and trust), its context and scope text, and the pool's knobs.
struct PoolInput<'r> {
    cs: Vec<Challenge>,
    context: String,
    scope_text: String,
    /// The pool's lessons (the eligible then), each at its index in the pool row.
    at: HashMap<&'r str, usize>,
    vector: Vec<String>,
    budget: usize,
    s: f64,
    seed: u64,
    /// The moment the lessons are taken at (the check's stop, else its row's ms).
    t: i64,
    /// A lesson of `cs` is at an undated facets line (`any_undated`).
    undated: bool,
}

impl PoolInput<'_> {
    /// Whether the replay places the version of `c` the check read (`World::derived`): its pool row's
    /// logged version when the row logged one (stored or not), else the one live at `t`.
    fn derived(&self, world: &World, row: &PoolRow, c: &Challenge) -> bool {
        let logged = self.at.get(c.id.as_str()).and_then(|&i| row.ver.get(i)).map(|v| &**v);
        world.derived(&c.id, self.t, logged)
    }
}

/// Whether the prefilter gate lets a check of `cs` run (hook.rs `pool`): the whole pipeline's gate.
fn gate_passes(cs: &[Challenge], p: &PoolInput) -> bool {
    crate::prefilter::skip(cs, &p.context).is_none()
}

/// The lessons a check showed its model (hook.rs `pool`): None when the prefilter gate skips it. The
/// whole pipeline, as production runs it: the oracle the kept parts (`pool_shown_in`) are tested against.
fn pool_shown(cs: &[Challenge], p: &PoolInput) -> Option<HashSet<String>> {
    gate_passes(cs, p).then(|| pool_fill(cs, p, &conscience::rank_scoped(cs, &conscience::work_text(&p.context), &p.scope_text)))
}

/// `pool_shown` from the parts `ix` holds for `cs` (`PoolIndex`): the same gate, ranking and fill.
fn pool_shown_in(cs: &[Challenge], p: &PoolInput, ix: &PoolIndex) -> Option<HashSet<String>> {
    if crate::prefilter::skip_in(cs, ix.turn.scores(0.0), &ix.turn_names, &ix.successors).is_some() {
        return None;
    }
    let ranked = conscience::rank_raw_in(cs, ix.work.scores(0.0), &ix.scope_names, &ix.successors);
    let eligible = crate::whole::eligible_in(cs, &ranked, &ix.scope_names, &ix.successors);
    let shortlist = || crate::vectors::shortlist_ranked_in(cs, &ranked, &ix.scope_names, &ix.successors, crate::vectors::SHORTLIST, &p.vector).0;
    Some(explored(p, eligible, shortlist, &ranked, &|c| ix.cost(cs, c)))
}

/// What a check past the gate shows (hook.rs `pool`): the eligible lessons of the pool, the shortlist
/// (`ranked`'s top `vectors::SHORTLIST` plus the logged vector hits) and the budget fill with
/// exploration. `ranked` is `rank_scoped` of `cs` over the work text.
fn pool_fill<'c>(cs: &'c [Challenge], p: &PoolInput, ranked: &[(f64, &'c Challenge)]) -> HashSet<String> {
    let eligible = crate::whole::eligible(cs, ranked, &p.scope_text);
    let shortlist = || crate::vectors::shortlist_ranked(cs, ranked, &p.scope_text, crate::vectors::SHORTLIST, &p.vector).0;
    explored(p, eligible, shortlist, ranked, &crate::whole::cost)
}

/// The fill with exploration over `eligible` (the pool's lessons of it) at the check's budget, share
/// and seed, each lesson's line costing `cost`: what it shows.
fn explored<'c>(
    p: &PoolInput,
    eligible: Vec<&'c Challenge>,
    shortlist: impl FnOnce() -> Vec<&'c Challenge>,
    ranked: &[(f64, &'c Challenge)],
    cost: &dyn Fn(&Challenge) -> usize,
) -> HashSet<String> {
    let eligible: Vec<&Challenge> = eligible.into_iter().filter(|c| p.at.contains_key(c.id.as_str())).collect();
    let e = crate::whole::explore_with(eligible, shortlist, ranked, p.budget, p.s, p.seed, cost);
    let drawn = e.boundary.iter().chain(&e.tail).map(|(_, c)| *c);
    e.filled.order.iter().copied().chain(drawn).map(|c| c.id.clone()).collect()
}

// ---- What a check's probes keep ----

/// What a check's probes keep of the ranking's inputs, by lesson index (`with_candidate`): a probe
/// swaps one lesson's wording, so only that lesson's part is counted again, then again once it is
/// swapped back. What no wording changes is kept whole: the names of the texts scopes are judged
/// against and the lessons' successors (trust.rs `successors` reads ids, links, sources, engineers,
/// trust and origins; a probe swaps a question, facets and consequence). Never a second copy of the
/// ranking: the production functions read these parts (`*_in`, `*_raw`, `*_with` forms).
trait Follow {
    /// Lesson `i` of `cs` has a new wording: its part follows. O(its documents).
    fn follow(&mut self, cs: &[Challenge], i: usize);
    /// The BM25 index of the lessons over the check's work text.
    fn work(&self) -> &conscience::Bm25;
}

/// The documents of every lesson of `cs` (conscience.rs `documents`), in order. O(L).
fn groups_of(cs: &[Challenge]) -> Vec<Vec<Vec<String>>> {
    cs.iter().map(conscience::documents).collect()
}

/// An early check's: the BM25 index of its lessons over its work text (`conscience::rank`'s word
/// match, read by `early_pool_from`), the work text's names (`rank` judges scopes against the work)
/// and the lessons' successors. Built once per check with probes: O(L + context).
struct EarlyIndex {
    work: conscience::Bm25,
    names: conscience::Names,
    successors: HashMap<String, String>,
}

impl EarlyIndex {
    fn new(cs: &[Challenge], work: &str) -> EarlyIndex {
        EarlyIndex { work: conscience::Bm25::new(&groups_of(cs), work), names: conscience::Names::of(work), successors: crate::trust::successors(cs) }
    }

    /// `conscience::rank` of `cs` over the work text, from the kept parts.
    fn ranked<'c>(&self, cs: &'c [Challenge]) -> Vec<(f64, &'c Challenge)> {
        conscience::rank_raw_in(cs, self.work.scores(0.0), &self.names, &self.successors)
    }
}

impl Follow for EarlyIndex {
    fn follow(&mut self, cs: &[Challenge], i: usize) {
        if let Some(c) = cs.get(i) {
            self.work.set(i, &conscience::documents(c));
        }
    }

    fn work(&self) -> &conscience::Bm25 {
        &self.work
    }
}

/// A pool check's: the BM25 index of its lessons over its work text (the ranking and the shortlist)
/// and over its turn's (the prefilter gate), the names of its scope text and of its turn's work text,
/// the lessons' successors, and each lesson's line cost (whole.rs `cost`). Built once per check with
/// probes: O(L + context).
struct PoolIndex {
    work: conscience::Bm25,
    turn: conscience::Bm25,
    scope_names: conscience::Names,
    turn_names: conscience::Names,
    successors: HashMap<String, String>,
    costs: Vec<usize>,
}

impl PoolIndex {
    fn new(cs: &[Challenge], p: &PoolInput) -> PoolIndex {
        let groups = groups_of(cs);
        let turn_text = conscience::work_text(crate::prefilter::turn(&p.context));
        PoolIndex {
            work: conscience::Bm25::new(&groups, &conscience::work_text(&p.context)),
            turn: conscience::Bm25::new(&groups, &turn_text),
            scope_names: conscience::Names::of(&p.scope_text),
            turn_names: conscience::Names::of(&turn_text),
            successors: crate::trust::successors(cs),
            costs: cs.iter().map(crate::whole::cost).collect(),
        }
    }

    /// `c`'s line cost: the one kept for it when `c` is a lesson of `cs` (by address), else whole.rs
    /// `cost`. O(1).
    fn cost(&self, cs: &[Challenge], c: &Challenge) -> usize {
        index_in(cs, c).and_then(|i| self.costs.get(i).copied()).unwrap_or_else(|| crate::whole::cost(c))
    }
}

impl Follow for PoolIndex {
    fn follow(&mut self, cs: &[Challenge], i: usize) {
        let Some(c) = cs.get(i) else { return };
        let docs = conscience::documents(c);
        self.work.set(i, &docs);
        self.turn.set(i, &docs);
        if let Some(k) = self.costs.get_mut(i) {
            *k = crate::whole::cost(c);
        }
    }

    fn work(&self) -> &conscience::Bm25 {
        &self.work
    }
}

/// The index of `c` in `cs` when `c` is one of its elements (the same address), else None. O(1).
fn index_in(cs: &[Challenge], c: &Challenge) -> Option<usize> {
    let offset = std::ptr::from_ref(c).addr().checked_sub(cs.as_ptr().addr())?;
    let i = offset / std::mem::size_of::<Challenge>();
    cs.get(i).filter(|at| std::ptr::eq(*at, c)).map(|_| i)
}

/// The eligible lessons A's replay keeps (for the diagnostics), from A's ranking `ranked`.
fn pool_eligible<'c>(cs: &'c [Challenge], p: &PoolInput, ranked: &[(f64, &'c Challenge)]) -> usize {
    crate::whole::eligible(cs, ranked, &p.scope_text).into_iter().filter(|c| p.at.contains_key(c.id.as_str())).count()
}

/// `world`'s lessons at the check as its pool read them: the session's askable ones (not had, not off
/// system; every eligible one, `at`: the row's index of each), each eligible one at its logged wording,
/// weight and trust.
fn pool_lessons(
    world: &World,
    row: &PoolRow,
    at: &HashMap<&str, usize>,
    (mut all, mut undated): (Vec<Challenge>, HashSet<String>),
    state: &str,
    t: i64,
) -> (Vec<Challenge>, bool) {
    let had = crate::hook::had_in(state);
    all.retain(|c| at.contains_key(c.id.as_str()) || (!had.contains(c.id.as_str()) && !c.off_system));
    for c in &mut all {
        if let Some(&i) = at.get(c.id.as_str()) {
            if let Some(v) = row.ver.get(i).and_then(|v| world.versions.line_at(v, t)) {
                place_at(c, v, &mut undated);
            }
            c.weight = row.w.get(i).copied().unwrap_or(c.weight);
            c.trust = row.trust.get(i).copied().unwrap_or(c.trust);
            // Eligible then: on the work's system. Dormancy stays as derived, so B can lose a dormant recall.
            c.off_system = false;
        }
        if let Some(said) = world.corrections.get(&c.id) {
            c.correction.clone_from(said);
        }
    }
    let undated = any_undated(&all, &undated);
    (all, undated)
}

fn pool_input<'r>(world: &World, row: &'r PoolRow, f: &SessionFiles, session: &str, check: &str) -> Result<PoolInput<'r>, Unreproducible> {
    let at = line_at(&f.ctx, &format!("#borg-checking @{check}")).ok_or(Unreproducible::NoMarker)?;
    let state = f.ctx.get(..at).unwrap_or_default();
    let message = crate::hook::proposal_of(&f.edits, check).unwrap_or_default();
    let t = world.stops.get(check).copied().unwrap_or(row.ms);
    let at: HashMap<&str, usize> = row.ids.iter().enumerate().map(|(i, id)| (&**id, i)).collect();
    let (cs, undated) = pool_lessons(world, row, &at, world.at(session, &f.place, t), state, t);
    let scopes: Vec<String> = cs.iter().filter(|c| at.contains_key(c.id.as_str())).flat_map(|c| c.scope.iter().cloned()).collect();
    let vector = row.ids.iter().zip(&row.flags).filter(|(_, f)| *f & crate::pools::VECTOR != 0).map(|(id, _)| id.to_string()).collect();
    let seed = crate::hook::tail_seed(session, check, &crate::select::summary::Summary::default());
    Ok(PoolInput {
        cs,
        context: format!("{state}{message}"),
        scope_text: format!("{}\n{message}\n{}", f.place, scopes.join("\n")),
        at,
        vector,
        budget: row.budget,
        s: row.s,
        seed,
        t,
        undated,
    })
}

fn pool_check(world: &World, row: &PoolRow, f: &SessionFiles, ds: &[&Delivery], tally: &mut Tally) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let p = pool_input(world, row, f, first.session, first.check)?;
    tally.diagnostics.no_message += usize::from(crate::hook::proposal_of(&f.edits, first.check).is_none());
    tally.diagnostics.facets_undated += usize::from(p.undated);
    let empty = HashSet::new();
    let placed = |c: &Challenge| p.derived(world, row, c);
    // A's ranking, read once by its fill and by the diagnostics' eligible count.
    let ranked = conscience::rank_scoped(&p.cs, &conscience::work_text(&p.context), &p.scope_text);
    let a = gate_passes(&p.cs, &p).then(|| pool_fill(&p.cs, &p, &ranked));
    let b = pool_shown(&swapped(&p.cs, world.store.rewrites, placed), &p);
    pool_diagnostics(row, &p, &ranked, a.as_ref(), &mut tally.diagnostics);
    let (a, b) = (a.unwrap_or_default(), b.unwrap_or(empty));
    for (d, ver) in pool_versions(world, row, &p.at, ds, tally) {
        tally.reached(d, world.stale(d.lesson, ver), a.contains(d.lesson), b.contains(d.lesson), world.direction(d.lesson));
    }
    // Unlabelled rewritten lessons the replay places (an unplaced one is stale: never swapped, never counted).
    let labelled: HashSet<&str> = ds.iter().map(|d| d.lesson).collect();
    let unlabelled: HashSet<&str> =
        p.cs.iter().filter(|c| world.store.rewrites.contains_key(&c.id) && !labelled.contains(c.id.as_str()) && placed(c)).map(|c| c.id.as_str()).collect();
    let candidates = row.ids.iter().map(|i| &**i).filter(|id| unlabelled.contains(id));
    tally.extras(&world.channels_of(first.check, first.channel), candidates, &a, &b);
    Ok(())
}

/// The deliveries of a pool check whose lesson the pool logged at a stored version, with that version;
/// the others missed in `tally`.
fn pool_versions<'d, 'a, 'r>(
    world: &World,
    row: &'r PoolRow,
    at: &HashMap<&str, usize>,
    ds: &[&'d Delivery<'a>],
    tally: &mut Tally,
) -> Vec<(&'d Delivery<'a>, &'r str)> {
    let mut out = Vec::with_capacity(ds.len());
    for &d in ds {
        let Some(&i) = at.get(d.lesson) else {
            tally.miss(d, Unreproducible::NotInPool);
            continue;
        };
        match row.ver.get(i).filter(|v| world.versions.of(v).is_some()) {
            Some(ver) => out.push((d, &**ver)),
            None => tally.miss(d, Unreproducible::NoVersion),
        }
    }
    out
}

fn pool_diagnostics<'c>(row: &PoolRow, p: &'c PoolInput, ranked: &[(f64, &'c Challenge)], a: Option<&HashSet<String>>, d: &mut Diagnostics) {
    d.pool_checks += 1;
    let kept = pool_eligible(&p.cs, p, ranked);
    d.eligible_differs += usize::from(kept != row.ids.len());
    d.eligible_dropped += row.ids.len().saturating_sub(kept);
    let Some(a) = a else {
        d.gate_skips_a += 1;
        return;
    };
    let logged: HashSet<&str> = row.ids.iter().zip(&row.role).filter(|(_, r)| **r != crate::pools::NOT_SHOWN).map(|(id, _)| &**id).collect();
    let both = a.iter().filter(|id| logged.contains(id.as_str())).count();
    d.pool_shown_same += usize::from(logged.len() == a.len() && both == a.len());
    (d.shown_logged, d.shown_a, d.shown_both) = (d.shown_logged + logged.len(), d.shown_a + a.len(), d.shown_both + both);
}

// ---- Attempt 2: candidates scored per lesson ----

/// One map lesson at one replayed check: the channels its reach is on (a labelled one's: its own
/// delivery's; an unlabelled one's: every channel the check logged), its label there (None: unlabelled,
/// it counts in the moved reaches), whether the check read another wording than its base or one the
/// replay cannot place (only a labelled one is kept then, to be counted as stale), and whether A, each
/// candidate and the level probe reach it. It counts only where each of its channels is judged.
struct Probe {
    lesson: usize,
    channels: Vec<Channel>,
    class: Option<Class>,
    stale: bool,
    a: bool,
    b: Vec<bool>,
    no_early: bool,
}

/// A map lesson to probe at a check: its index in the check's lessons (`i`) and in `Scoring::ids`
/// (`k`), its label there and the channel of the delivery it labels (None: unlabelled), and whether the
/// replay knows the version the check read (`World::derived`; a labelled one's always: else it missed).
#[derive(Debug, Clone, Copy)]
struct Target {
    i: usize,
    k: usize,
    class: Option<Class>,
    channel: Option<Channel>,
    derived: bool,
}

/// One `score` pass: the map's lessons (by id), their bases and candidates, every probe, the words their
/// `up` deliveries matched per channel, and the fidelity units of every labelled delivery in the window.
struct Scoring<'m> {
    ids: Vec<&'m str>,
    at: HashMap<&'m str, usize>,
    cands: Vec<&'m [Candidate]>,
    bases: Vec<String>,
    probes: Vec<Probe>,
    /// Per lesson, per channel: each matched word's highest idf.
    matched: Vec<BTreeMap<Channel, HashMap<String, f64>>>,
    fid: Tally,
}

impl<'m> Scoring<'m> {
    /// The asked lessons in id order, each with its base as given. O(map).
    fn new(asked: &'m HashMap<String, Probed>) -> Scoring<'m> {
        let mut ids: Vec<&str> = asked.keys().map(String::as_str).collect();
        ids.sort_unstable();
        Scoring {
            at: ids.iter().enumerate().map(|(k, id)| (*id, k)).collect(),
            cands: ids.iter().map(|id| asked.get(*id).map_or(&[][..], |p| p.candidates.as_slice())).collect(),
            bases: ids.iter().map(|id| asked.get(*id).map(|p| p.base.clone()).unwrap_or_default()).collect(),
            matched: vec![BTreeMap::new(); ids.len()],
            ids,
            probes: Vec::new(),
            fid: Tally::default(),
        }
    }

    /// The map lessons to probe among `cs`: the deliveries `known` labels at the check, each with its
    /// channel (a labelled delivery the replay missed is left out), and the unlabelled ones `unlabelled`
    /// admits, each with whether `derived` places its version. O(L).
    fn targets(
        &self,
        cs: &[Challenge],
        ds: &[&Delivery],
        known: &[&Delivery],
        unlabelled: impl Fn(&Challenge) -> bool,
        derived: impl Fn(&Challenge) -> bool,
    ) -> Vec<Target> {
        let mut label: HashMap<&str, Option<(Class, Channel)>> = ds.iter().map(|d| (d.lesson, None)).collect();
        label.extend(known.iter().map(|d| (d.lesson, Some((d.class, d.channel)))));
        let target = |(i, c): (usize, &Challenge)| {
            let &k = self.at.get(c.id.as_str())?;
            match label.get(c.id.as_str()) {
                Some(&Some((class, channel))) => Some(Target { i, k, class: Some(class), channel: Some(channel), derived: true }),
                Some(None) => None,
                None => unlabelled(c).then(|| Target { i, k, class: None, channel: None, derived: derived(c) }),
            }
        };
        cs.iter().enumerate().filter_map(target).collect()
    }

    /// Probes target `t` at a check that logged `checked` (A's reach `a`): each candidate swapped in for
    /// that lesson alone (in `cs` and in `ix`), ranked by `reach`, then swapped back. Whether it was
    /// scored (not stale). O(K) rankings.
    fn probe<X: Follow>(
        &mut self,
        cs: &mut [Challenge],
        ix: &mut X,
        t: Target,
        checked: &[Channel],
        a: &HashSet<String>,
        reach: &impl Fn(&[Challenge], &X, &str) -> bool,
    ) -> bool {
        let Some(c) = cs.get(t.i) else { return false };
        let (id, a) = (c.id.clone(), a.contains(&c.id));
        let stale = !t.derived || self.bases.get(t.k).is_none_or(|b| *b != c.ver());
        let mut b = Vec::new();
        if !stale {
            for cand in self.cands.get(t.k).copied().unwrap_or_default() {
                b.push(with_candidate(cs, ix, t.i, cand, |cs, ix| reach(cs, ix, &id)));
            }
        }
        if !stale || t.class.is_some() {
            let channels = t.channel.map_or_else(|| checked.to_vec(), |ch| vec![ch]);
            let no_early = !channels.contains(&Channel::Early) && a;
            self.probes.push(Probe { lesson: t.k, channels, class: t.class, stale, a, b, no_early });
        }
        !stale
    }

    /// Adds the words lesson `t` shares with the work text `work` indexes (conscience.rs `matched_terms`,
    /// at its idf).
    fn matched_in(&mut self, work: &conscience::Bm25, t: Target, channel: Channel) {
        let Some(m) = self.matched.get_mut(t.k) else { return };
        let words = m.entry(channel).or_default();
        for (w, idf) in conscience::matched_terms(work, t.i) {
            let e = words.entry(w).or_insert(idf);
            *e = e.max(idf);
        }
    }

    /// Probes every target at a check that logged `checked` (`ix` holds the ranking's parts for `cs`)
    /// and adds the matched words of its scored `up` deliveries, on each one's channel.
    fn probe_all<X: Follow>(
        &mut self,
        cs: &mut [Challenge],
        ix: &mut X,
        targets: &[Target],
        checked: &[Channel],
        a: &HashSet<String>,
        reach: impl Fn(&[Challenge], &X, &str) -> bool,
    ) {
        let mut ups = Vec::new();
        for &t in targets {
            if self.probe(cs, ix, t, checked, a, &reach)
                && t.class == Some(Class::Up)
                && let Some(channel) = t.channel
            {
                ups.push((t, channel));
            }
        }
        // Every probe swapped back: `ix` indexes the stored wordings again.
        ups.into_iter().for_each(|(t, channel)| self.matched_in(ix.work(), t, channel));
    }

    /// The scores on the judged channels (the fidelity of every labelled delivery decides them).
    fn finish(self) -> Scored {
        let channels = channel_rows(self.fid.units.iter());
        let judged = judged_of(&channels);
        let mut lessons: Vec<LessonScores> = self
            .bases
            .into_iter()
            .zip(&self.cands)
            .map(|(base, c)| LessonScores { base, candidates: vec![Score::default(); c.len()], ..LessonScores::default() })
            .collect();
        for p in self.probes.iter().filter(|p| all_judged(&p.channels, &judged)) {
            if let Some(l) = lessons.get_mut(p.lesson) {
                l.add(p);
            }
        }
        for (l, m) in lessons.iter_mut().zip(&self.matched) {
            l.matched = most_informative(m.iter().filter(|(ch, _)| judged.contains(ch)).map(|(_, words)| words));
        }
        let lessons = self.ids.iter().map(|id| (*id).to_string()).zip(lessons).collect();
        Scored { channels, judged, lessons, unreproducible: self.fid.missing, facets_undated: self.fid.diagnostics.facets_undated }
    }
}

/// `reach` over `cs` with `cand` swapped in for lesson `i` alone, `ix` following it; `cs` and `ix`
/// restored after, whatever `reach` returns. O(lesson `i`'s documents) + `reach`.
fn with_candidate<X: Follow>(cs: &mut [Challenge], ix: &mut X, i: usize, cand: &Candidate, reach: impl Fn(&[Challenge], &X) -> bool) -> bool {
    let Some(c) = cs.get_mut(i) else { return false };
    let stored = swap_in(c, cand.clone());
    ix.follow(cs, i);
    let reached = reach(cs, ix);
    if let Some(c) = cs.get_mut(i) {
        swap_in(c, stored);
    }
    ix.follow(cs, i);
    reached
}

/// The words of `maps` by their highest idf, descending, then by word.
fn most_informative<'w>(maps: impl Iterator<Item = &'w HashMap<String, f64>>) -> Vec<String> {
    let mut best: HashMap<&str, f64> = HashMap::new();
    for (w, &idf) in maps.flatten() {
        let e = best.entry(w.as_str()).or_insert(idf);
        *e = e.max(idf);
    }
    let mut words: Vec<(&str, f64)> = best.into_iter().collect();
    words.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    words.into_iter().map(|(w, _)| w.to_string()).collect()
}

impl LessonScores {
    /// Counts one probe: a labelled one in the reaches (or as stale), an unlabelled one in the moved
    /// reaches of each candidate and of the level probe.
    fn add(&mut self, p: &Probe) {
        match (p.class, p.stale) {
            (Some(Class::Never), true) => self.stale.never += 1,
            (Some(Class::Up), true) => self.stale.up += 1,
            (Some(class), false) => {
                self.a.reach_mut(class).count(p.a, p.a);
                self.candidates.iter_mut().zip(&p.b).for_each(|(s, &b)| s.reach_mut(class).count(p.a, b));
                self.no_early.reach_mut(class).count(p.a, p.no_early);
            }
            (None, _) => {
                self.candidates.iter_mut().zip(&p.b).for_each(|(s, &b)| s.moved(p.a, b));
                self.no_early.moved(p.a, p.no_early);
            }
        }
    }
}

impl Score {
    fn reach_mut(&mut self, class: Class) -> &mut Reach {
        match class {
            Class::Up => &mut self.up,
            Class::Never => &mut self.never,
        }
    }

    /// An unlabelled reach this wording adds (`!a && b`) or drops (`a && !b`).
    fn moved(&mut self, a: bool, b: bool) {
        self.extra_b += usize::from(!a && b);
        self.lost_b += usize::from(a && !b);
    }
}

impl Reach {
    /// Counts one delivery A (`a`) and B (`b`) reach or not.
    fn count(&mut self, a: bool, b: bool) {
        self.n += 1;
        self.a += usize::from(a);
        self.b += usize::from(b);
        self.lost += usize::from(a && !b);
        self.gained += usize::from(!a && b);
    }
}

fn score_check(world: &World, rows: &HashMap<&str, PoolRow>, f: &SessionFiles, ds: &[&Delivery], sc: &mut Scoring) {
    let Some(first) = ds.first() else { return };
    let result = route(rows, first).and_then(|row| match row {
        None => early_score(world, f, ds, sc),
        Some(row) => pool_score(world, row, f, ds, sc),
    });
    if let Err(why) = result {
        ds.iter().for_each(|d| sc.fid.miss(d, why));
    }
}

/// Whether `c` can come early on `topics` (conscience.rs `early_pool` and `standing_pool`'s topic
/// rules, joined): its wording cannot change that, only whether it passes the bar.
fn early_eligible(c: &Challenge, on_topic: &conscience::Names, any: bool) -> bool {
    c.scope.iter().any(|s| on_topic.contains(s)) || (any && (c.consolidated || c.scope.is_empty()))
}

/// An early check scored: A once (every labelled delivery's fidelity unit), then each map lesson
/// labelled there or eligible on its topics probed per candidate. With targets, A is ranked from the
/// index the probes keep, so it is ranked once.
fn early_score(world: &World, f: &SessionFiles, ds: &[&Delivery], sc: &mut Scoring) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let (context, topics) = early_inputs(&f.ctx, first.check)?;
    let (mut cs, mut undated) = world.at(first.session, &f.place, first.ms);
    let live = early_versions(world, &mut cs, &mut undated, first.ms, ds, &mut sc.fid);
    sc.fid.diagnostics.facets_undated += usize::from(any_undated(&cs, &undated));
    let done = crate::hook::had_in(context);
    let known: Vec<&Delivery> = live.iter().map(|(d, _)| *d).collect();
    let on_topic = conscience::Names::of_all(topics.iter().map(String::as_str));
    let any = topics.iter().any(|t| t == conscience::ANY);
    let targets = sc.targets(&cs, ds, &known, |c| early_eligible(c, &on_topic, any), |c| world.derived(&c.id, first.ms, None));
    let work = conscience::work_text(context);
    let mut ix = (!targets.is_empty()).then(|| EarlyIndex::new(&cs, &work));
    let a = match &ix {
        Some(ix) => early_delivered_from(&cs, &ix.ranked(&cs), &topics, &done),
        None => early_delivered(&cs, context, &topics, &done),
    };
    for d in &known {
        sc.fid.reached(d, false, a.contains(d.lesson), a.contains(d.lesson), None);
    }
    let Some(ix) = ix.as_mut() else { return Ok(()) };
    let reach = |cs: &[Challenge], ix: &EarlyIndex, id: &str| early_delivered_from(cs, &ix.ranked(cs), &topics, &done).contains(id);
    sc.probe_all(&mut cs, ix, &targets, &world.channels_of(first.check, Channel::Early), &a, reach);
    Ok(())
}

/// A pool check scored: A once, then each map lesson labelled there or in the pool probed per
/// candidate. With targets, A is ranked from the index the probes keep, so it is ranked once.
fn pool_score(world: &World, row: &PoolRow, f: &SessionFiles, ds: &[&Delivery], sc: &mut Scoring) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let mut p = pool_input(world, row, f, first.session, first.check)?;
    sc.fid.diagnostics.facets_undated += usize::from(p.undated);
    let mut cs = std::mem::take(&mut p.cs);
    let known: Vec<&Delivery> = pool_versions(world, row, &p.at, ds, &mut sc.fid).into_iter().map(|(d, _)| d).collect();
    let targets = sc.targets(&cs, ds, &known, |c| p.at.contains_key(c.id.as_str()), |c| p.derived(world, row, c));
    let mut ix = (!targets.is_empty()).then(|| PoolIndex::new(&cs, &p));
    let a = match &ix {
        Some(ix) => pool_shown_in(&cs, &p, ix),
        None => pool_shown(&cs, &p),
    }
    .unwrap_or_default();
    for d in ds.iter().filter(|d| known.iter().any(|k| k.lesson == d.lesson)) {
        sc.fid.reached(d, false, a.contains(d.lesson), a.contains(d.lesson), None);
    }
    let Some(ix) = ix.as_mut() else { return Ok(()) };
    let reach = |cs: &[Challenge], ix: &PoolIndex, id: &str| pool_shown_in(cs, &p, ix).is_some_and(|s| s.contains(id));
    sc.probe_all(&mut cs, ix, &targets, &world.channels_of(first.check, first.channel), &a, reach);
    Ok(())
}

// ---- Readout ----

/// The readout over `strata` (one store's units, or each store's when pooled), its clauses over the
/// `judged` channels' units.
fn readout(strata: &[&[Unit]], judged: &[Channel], extra_b: usize, lost_b: usize) -> Readout {
    let all = || strata.iter().flat_map(|s| s.iter());
    let labelled = all().count();
    let reached_a = all().filter(|u| u.ok && u.a).count();
    Readout {
        labelled,
        reached_a,
        fidelity: (labelled > 0).then(|| share(reached_a, labelled)),
        channels: channel_rows(all()),
        judged: judged.to_vec(),
        never: diff(strata, Class::Never, judged),
        up: diff(strata, Class::Up, judged),
        stale: Stale::of(all().filter(|u| judged.contains(&u.channel))),
        extra_b,
        lost_b,
        by_channel: (!judged.is_empty()).then(|| by_channel(strata, judged)),
        by_direction: (!judged.is_empty()).then(|| by_direction(strata, judged)),
        level: (!judged.is_empty()).then(|| level(strata, judged)),
    }
}

/// B − A on each class over the units of `strata` `keep` takes (`diff`'s units, narrowed).
fn classes(strata: &[&[Unit]], judged: &[Channel], keep: impl Fn(&Unit) -> bool) -> Classes {
    let of = |class: Class| diff_by(strata, |u| counted(u, class, judged) && keep(u), |u| u.b);
    Classes { never: of(Class::Never), up: of(Class::Up) }
}

/// B − A per judged channel, in channel order (reported).
fn by_channel(strata: &[&[Unit]], judged: &[Channel]) -> Vec<ChannelDiff> {
    let mut channels = judged.to_vec();
    channels.sort_unstable();
    channels.into_iter().map(|channel| ChannelDiff { channel, diff: classes(strata, judged, |u| u.channel == channel) }).collect()
}

/// B − A per rewrite direction among the counted units, in direction order (none first; reported).
fn by_direction(strata: &[&[Unit]], judged: &[Channel]) -> Vec<DirectionDiff> {
    let counted_at = |u: &&Unit| counted(u, Class::Up, judged) || counted(u, Class::Never, judged);
    let directions: std::collections::BTreeSet<Option<crate::variants::Direction>> =
        strata.iter().flat_map(|s| s.iter()).filter(counted_at).map(|u| u.direction).collect();
    directions.into_iter().map(|direction| DirectionDiff { direction, diff: classes(strata, judged, |u| u.direction == direction) }).collect()
}

/// The level probe (reported): over the counted early deliveries, the stored wording never delivered
/// early (it reaches none of them) against A.
fn level(strata: &[&[Unit]], judged: &[Channel]) -> Classes {
    let of = |class: Class| diff_by(strata, |u| counted(u, class, judged) && u.channel == Channel::Early, |_| false);
    Classes { never: of(Class::Never), up: of(Class::Up) }
}

/// Whether unit `u` counts in `class`'s clause: reproducible, not stale, on a judged channel.
fn counted(u: &Unit, class: Class, judged: &[Channel]) -> bool {
    u.ok && !u.stale && u.class == class && judged.contains(&u.channel)
}

/// Each channel's fidelity over `units` (channels without a labelled delivery left out), in channel
/// order. O(units).
fn channel_rows<'u>(units: impl Iterator<Item = &'u Unit>) -> Vec<ChannelRow> {
    let mut by: BTreeMap<Channel, (usize, usize, usize)> = BTreeMap::new();
    for u in units {
        let e = by.entry(u.channel).or_default();
        (e.0, e.1, e.2) = (e.0 + 1, e.1 + usize::from(u.ok), e.2 + usize::from(u.ok && u.a));
    }
    by.into_iter()
        .map(|(channel, (labelled, reproducible, reached_a))| ChannelRow { channel, labelled, reproducible, reached_a, fidelity: share(reached_a, labelled) })
        .collect()
}

/// Whether `channels` is not empty and each of them is `judged`: an unlabelled reach at a check counts
/// only then (it has no channel of its own to be judged on).
fn all_judged(channels: &[Channel], judged: &[Channel]) -> bool {
    !channels.is_empty() && channels.iter().all(|c| judged.contains(c))
}

/// The channels whose fidelity reaches `FIDELITY`: judged; the others are reported only.
fn judged_of(rows: &[ChannelRow]) -> Vec<Channel> {
    rows.iter().filter(|r| r.fidelity >= FIDELITY).map(|r| r.channel).collect()
}

impl Stale {
    /// The reproducible stale units of `units`, per class.
    fn of<'u>(units: impl Iterator<Item = &'u Unit>) -> Stale {
        units.filter(|u| u.ok && u.stale).fold(Stale::default(), |mut s, u| {
            match u.class {
                Class::Never => s.never += 1,
                Class::Up => s.up += 1,
            }
            s
        })
    }
}

fn share(k: usize, n: usize) -> f64 {
    if n == 0 { 0.0 } else { k as f64 / n as f64 }
}

/// reach(B) − reach(A) over the reproducible units of `class` on the `judged` channels whose check read
/// the rewrite's base (stale ones left out, `Stale`), with its session bootstrap; None without any.
fn diff(strata: &[&[Unit]], class: Class, judged: &[Channel]) -> Option<Diff> {
    diff_by(strata, |u| counted(u, class, judged), |u| u.b)
}

/// reach(B) − reach(A) over the units of `strata` `keep` takes, B's reach of a unit being `b` of it,
/// with its session bootstrap; None without any.
fn diff_by(strata: &[&[Unit]], keep: impl Fn(&Unit) -> bool, b: impl Fn(&Unit) -> bool) -> Option<Diff> {
    let units: Vec<Vec<&Unit>> = strata.iter().map(|s| s.iter().filter(|u| keep(u)).collect()).collect();
    let n: usize = units.iter().map(Vec::len).sum();
    if n == 0 {
        return None;
    }
    let (ra, rb) = (share(units.iter().flatten().filter(|u| u.a).count(), n), share(units.iter().flatten().filter(|u| b(u)).count(), n));
    let groups: Vec<Vec<(f64, f64)>> = units.iter().map(|s| per_session(s, &b)).collect();
    let (lo, hi) = bootstrap(&groups);
    Some(Diff { n, sessions: groups.iter().map(Vec::len).sum(), reach_a: ra, reach_b: rb, mean: rb - ra, lo, hi })
}

/// Per session (in session order): (Σ (b − a), units), B's reach of a unit being `b` of it.
fn per_session(units: &[&Unit], b: impl Fn(&Unit) -> bool) -> Vec<(f64, f64)> {
    let mut by: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for u in units {
        let e = by.entry(u.session).or_default();
        e.0 += f64::from(u8::from(b(u))) - f64::from(u8::from(u.a));
        e.1 += 1.0;
    }
    by.into_values().collect()
}

/// The 2.5th and 97.5th percentiles of `RESAMPLES` session bootstrap means of Σd/Σn, each stratum's
/// sessions drawn within it (as select/replay.rs `stratified`, at the pre-registered resamples),
/// memory.rs `Rng` from `SEED`: deterministic.
fn bootstrap(strata: &[Vec<(f64, f64)>]) -> (f64, f64) {
    let mut rng = crate::memory::Rng::new(SEED);
    let mut values: Vec<f64> = Vec::with_capacity(RESAMPLES);
    for _ in 0..RESAMPLES {
        let (mut sum, mut n) = (0.0, 0.0);
        for g in strata.iter().filter(|g| !g.is_empty()) {
            for _ in 0..g.len() {
                let pick = usize::try_from(rng.next_u64() % g.len() as u64).unwrap_or(0);
                let (d, k) = g.get(pick).copied().unwrap_or_default();
                sum += d;
                n += k;
            }
        }
        if n > 0.0 {
            values.push(sum / n);
        }
    }
    values.sort_by(f64::total_cmp);
    let pct = |q: f64| values.get((q * (values.len().max(1) - 1) as f64).round() as usize).copied().unwrap_or(0.0);
    (pct(0.025), pct(0.975))
}

/// The pre-registered decision over the pooled readout.
fn decide(r: &Readout) -> (Verdict, String) {
    if r.fidelity.is_none() {
        return (Verdict::NotRun, "no labelled deliveries".into());
    }
    if r.judged.is_empty() {
        let each: Vec<String> = r.channels.iter().map(|c| format!("{} {:.3}", c.channel.name(), c.fidelity)).collect();
        return (
            Verdict::NotRun,
            format!("no channel's fidelity reaches {FIDELITY:.2} ({}): the replay does not reproduce the decisions; fix the verb first", each.join(", ")),
        );
    }
    let (Some(never), Some(up)) = (&r.never, &r.up) else {
        let what = if r.never.is_none() { "never" } else { "up" };
        return (Verdict::NotRun, format!("no reproducible `{what}` deliveries: that clause cannot be computed"));
    };
    let primary = never.hi < 0.0;
    let harm = up.lo > HARM;
    let why = format!(
        "primary (never: hi {:+.3} < 0) {}, harm (up: lo {:+.3} > {HARM:+.2}) {}",
        never.hi,
        if primary { "met" } else { "not met" },
        up.lo,
        if harm { "met" } else { "not met" }
    );
    (if primary && harm { Verdict::Pass } else { Verdict::Fail }, why)
}

// ---- Display ----

impl fmt::Display for Report {
    /// The fidelity anchor first, then the verdict and its clauses, then each store.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "wording replay, tier 1 (0 tokens)")?;
        write_fidelity(f, "pooled", &self.pooled)?;
        self.stores.iter().try_for_each(|s| write_fidelity(f, &s.name, &s.readout))?;
        writeln!(f, "tier 1: {} ({})", verdict_name(self.verdict), self.reason)?;
        // Without a judged channel nothing else is read: the clauses are not printed.
        if !self.pooled.judged.is_empty() {
            write_clauses(f, "pooled", &self.pooled)?;
            self.stores.iter().try_for_each(|s| write_clauses(f, &format!("{} (cutoff {}, {} rewrites)", s.name, s.cutoff_ms, s.rewrites), &s.readout))?;
        }
        // Where the replay departs from production: what to fix when the anchor fails.
        self.stores.iter().try_for_each(|s| write_departures(f, s))
    }
}

fn verdict_name(v: Verdict) -> &'static str {
    match v {
        Verdict::Pass => "PASS",
        Verdict::Fail => "FAIL",
        Verdict::NotRun => "NOT RUN",
    }
}

fn write_fidelity(f: &mut fmt::Formatter<'_>, name: &str, r: &Readout) -> fmt::Result {
    let Some(x) = r.fidelity else { return writeln!(f, "fidelity anchor {name}: no labelled deliveries") };
    write!(f, "fidelity anchor {name}: {x:.3} ({}/{}, bar {FIDELITY:.2} per channel)", r.reached_a, r.labelled)?;
    for c in &r.channels {
        let role = if r.judged.contains(&c.channel) { "judged" } else { "reported" };
        write!(f, "  {} {:.3} ({}/{}, {} replayable, {role})", c.channel.name(), c.fidelity, c.reached_a, c.labelled, c.reproducible)?;
    }
    writeln!(f)
}

fn write_diff(f: &mut fmt::Formatter<'_>, label: &str, d: Option<&Diff>) -> fmt::Result {
    match d {
        Some(d) => writeln!(
            f,
            "  {label}: reach A {:.3} -> B {:.3}, B-A {:+.3} [{:+.3}, {:+.3}] (n={}, sessions={})",
            d.reach_a, d.reach_b, d.mean, d.lo, d.hi, d.n, d.sessions
        ),
        None => writeln!(f, "  {label}: NOT RUN (no reproducible deliveries)"),
    }
}

fn write_clauses(f: &mut fmt::Formatter<'_>, name: &str, r: &Readout) -> fmt::Result {
    let judged: Vec<&str> = r.judged.iter().map(|c| c.name()).collect();
    writeln!(f, "{name} (judged channels: {}):", judged.join(", "))?;
    write_diff(f, "never (primary, hi < 0)", r.never.as_ref())?;
    write_diff(f, &format!("up (harm, lo > {HARM:+.2})"), r.up.as_ref())?;
    writeln!(f, "  stale (read another wording than the rewrite's base; left out of both): never {}, up {}", r.stale.never, r.stale.up)?;
    writeln!(f, "  unlabelled rewritten lessons in the same checks: B adds {}, drops {}", r.extra_b, r.lost_b)?;
    write_reports(f, r)
}

/// The reports beside the clauses (`Readout::by_channel`, `by_direction`, `level`), marked as not
/// deciding.
fn write_reports(f: &mut fmt::Formatter<'_>, r: &Readout) -> fmt::Result {
    for c in r.by_channel.iter().flatten() {
        write_classes(f, &format!("{} (reported)", c.channel.name()), &c.diff)?;
    }
    for d in r.by_direction.iter().flatten() {
        write_classes(f, &format!("direction {} (reported)", d.direction.map_or("none", crate::variants::Direction::name)), &d.diff)?;
    }
    match &r.level {
        Some(l) => write_classes(f, "level probe, A never delivered early vs A, early deliveries (reported)", l),
        None => Ok(()),
    }
}

fn write_classes(f: &mut fmt::Formatter<'_>, name: &str, c: &Classes) -> fmt::Result {
    write_diff(f, &format!("{name} never"), c.never.as_ref())?;
    write_diff(f, &format!("{name} up"), c.up.as_ref())
}

fn write_departures(f: &mut fmt::Formatter<'_>, s: &StoreReport) -> fmt::Result {
    writeln!(f, "{}:", s.name)?;
    let missing: Vec<String> = s.unreproducible.iter().map(|(k, n)| format!("{k} {n}")).collect();
    writeln!(f, "  unreproducible: {}", if missing.is_empty() { "none".into() } else { missing.join(", ") })?;
    let d = &s.diagnostics;
    writeln!(
        f,
        "  departures: pool checks {} (A shows the logged pool exactly {}, shown logged/A/both {}/{}/{}, eligible fewer {} dropping {}, A's gate skips {}, no message {}); early rel within 0.01 {}/{}; facets undated {}",
        d.pool_checks,
        d.pool_shown_same,
        d.shown_logged,
        d.shown_a,
        d.shown_both,
        d.eligible_differs,
        d.eligible_dropped,
        d.gate_skips_a,
        d.no_message,
        d.early_rel_same,
        d.early_rel,
        d.facets_undated
    )
}

/// `borg debug wording` usage: one `--store` per store, each followed by its own options.
pub const USAGE: &str = "usage: borg debug wording --store DIR [--before MS] [--copied-from DIR] [--store DIR ...] [--json]";

/// One `--store` of the command line with the options that follow it.
#[derive(Debug, Default, PartialEq, Eq)]
struct StoreArg<'a> {
    dir: &'a str,
    before: Option<i64>,
    copied_from: Option<&'a str>,
}

/// A usage error of `borg debug wording`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum ArgsError {
    #[error("{0} needs a value")]
    Missing(String),
    #[error("{0} must follow a --store")]
    Orphan(String),
    #[error("--before {0}: not epoch ms")]
    Number(String),
    #[error("unknown option {0}")]
    Unknown(String),
    #[error("no --store")]
    NoStore,
}

/// The stores and `--json` of `args`. Options before the first `--store` are an error, so no option
/// silently applies to the wrong store. O(args).
fn parse_args<'a>(args: &[&'a str]) -> Result<(Vec<StoreArg<'a>>, bool), ArgsError> {
    let (mut stores, mut json) = (Vec::<StoreArg>::new(), false);
    let mut it = args.iter().copied();
    while let Some(flag) = it.next() {
        if flag == "--json" {
            json = true;
            continue;
        }
        let value = it.next().ok_or_else(|| ArgsError::Missing(flag.into()))?;
        set_option(&mut stores, flag, value)?;
    }
    if stores.is_empty() {
        return Err(ArgsError::NoStore);
    }
    Ok((stores, json))
}

/// Applies the option `flag value`: `--store` begins a store, the others set the last one's.
fn set_option<'a>(stores: &mut Vec<StoreArg<'a>>, flag: &str, value: &'a str) -> Result<(), ArgsError> {
    if flag == "--store" {
        stores.push(StoreArg { dir: value, ..StoreArg::default() });
        return Ok(());
    }
    match (flag, stores.last_mut()) {
        ("--before", Some(last)) => last.before = Some(value.parse().map_err(|_| ArgsError::Number(value.into()))?),
        ("--copied-from", Some(last)) => last.copied_from = Some(value),
        ("--before" | "--copied-from", None) => return Err(ArgsError::Orphan(flag.into())),
        _ => return Err(ArgsError::Unknown(flag.into())),
    }
    Ok(())
}

/// Why a store's rewrites or cutoff cannot be taken.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum LoadError {
    #[error("{0}: no verdicts to split")]
    NoVerdicts(String),
    #[error(
        "{0}: an open variant records no cutoff (every line reword writes records one: was it edited by hand?): remove its line from variants.jsonl, then reword (re-running alone never fixes it: reword skips a lesson whose wording has a line)"
    )]
    Unrecorded(String),
    #[error(
        "{dir}: the open variants record the cutoffs {a} and {b}; the replay takes one per store: remove the lines of one cutoff from variants.jsonl, then reword"
    )]
    Differs { dir: String, a: i64, b: i64 },
    #[error(
        "{dir}: --before {given} is not the cutoff {recorded} the variants were written before: a rewrite is never scored on deliveries whose reasons it read"
    )]
    Mismatch { dir: String, given: i64, recorded: i64 },
}

/// The cutoff every line of `open` records (variants.rs `Line::before`): None without lines.
fn recorded<'l, 'a: 'l>(dir: &str, open: impl Iterator<Item = &'l crate::variants::Line<'a>>) -> Result<Option<i64>, LoadError> {
    let mut seen: Option<i64> = None;
    for l in open {
        let ms = l.before.ok_or_else(|| LoadError::Unrecorded(dir.into()))?;
        match seen {
            Some(a) if a != ms => return Err(LoadError::Differs { dir: dir.into(), a: a.min(ms), b: a.max(ms) }),
            _ => seen = Some(ms),
        }
    }
    Ok(seen)
}

/// A store's cutoff: the one its open variants were written before (`recorded`), which `--before` may
/// only repeat; without variants, `--before`, else the reword command's own default (variants.rs
/// `split_of`, its copied prefix left out), so both read the same split.
fn cutoff_of(a: &StoreArg, home: &Path, recorded: Option<i64>) -> Result<i64, LoadError> {
    match (recorded, a.before) {
        (Some(r), Some(given)) if r != given => Err(LoadError::Mismatch { dir: a.dir.into(), given, recorded: r }),
        (Some(ms), _) | (None, Some(ms)) => Ok(ms),
        (None, None) => {
            let log = crate::variants::log_in(home);
            let other = a.copied_from.map(|d| crate::variants::log_in(Path::new(d)));
            crate::variants::split_of(&log, other.as_deref(), None).before.ok_or_else(|| LoadError::NoVerdicts(a.dir.into()))
        }
    }
}

/// A store's rewrites as the replay takes them: `variants.jsonl`'s open variants of its current
/// lessons (variants.rs `open`, stale bases dropped), each with its base, and its cutoff (`cutoff_of`).
/// O(lessons + log lines).
fn rewrites_of(a: &StoreArg) -> Result<(PathBuf, HashMap<String, Rewrite>, i64), LoadError> {
    let home = PathBuf::from(a.dir);
    let lessons = home.join("lessons.jsonl");
    let current: HashMap<String, String> = conscience::load_unweighted(&lessons, None).into_iter().map(|c| (c.id.clone(), c.ver())).collect();
    let text = crate::variants::read(&lessons);
    let open = crate::variants::open(&text, |id| current.get(id).cloned());
    let cutoff = cutoff_of(a, &home, recorded(a.dir, open.values())?)?;
    let rewrites = open
        .into_iter()
        .map(|(id, l)| {
            // A chosen candidate swaps its whole group (`open` reads attempt 2's lines only).
            let (facets, direction) = (l.swapped_facets(), l.direction);
            (
                id.into_owned(),
                Rewrite { question: l.question.into_owned(), consequence: l.consequence.into_owned(), base: l.base.into_owned(), facets, direction },
            )
        })
        .collect();
    Ok((home, rewrites, cutoff))
}

/// `borg debug wording --store DIR [--before MS] [--copied-from DIR] ... [--json]`: tier 1 of the
/// rewording test (reports/wording.md), the production ranking replayed with each store's open
/// variants against its current wording, after the cutoff they were written before (`cutoff_of`),
/// pooled over the stores. 0 model calls. Exit code: 0 for a
/// readout (PASS, FAIL or NOT RUN alike), 1 when a store cannot be read, 2 for a usage error.
pub fn main(args: &[&str]) -> i32 {
    let (args, json) = match parse_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("borg debug wording: {e}\n{USAGE}");
            return 2;
        }
    };
    let mut loaded = Vec::with_capacity(args.len());
    for a in &args {
        match rewrites_of(a) {
            Ok(l) => loaded.push((a.dir, l)),
            Err(e) => {
                eprintln!("borg debug wording: {e}");
                return 1;
            }
        }
    }
    let stores: Vec<Store> = loaded.iter().map(|(name, (home, rewrites, cutoff_ms))| Store { name, home, rewrites, cutoff_ms: *cutoff_ms }).collect();
    match replay_all(&stores) {
        Ok(r) if json => match serde_json::to_string_pretty(&r) {
            Ok(s) => {
                println!("{s}");
                0
            }
            Err(e) => {
                eprintln!("borg debug wording: {e}");
                1
            }
        },
        Ok(r) => {
            print!("{r}");
            0
        }
        Err(e) => {
            eprintln!("borg debug wording: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "s-1";
    const WORDS: &str = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike november oscar papa quebec romeo sierra tango";

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-wording-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("state")).unwrap();
        d
    }

    fn lesson(id: &str, question: &str, scope: &[&str]) -> String {
        serde_json::json!({"id": id, "origin_ms": 1000, "question": question, "consequence": "", "scope": scope, "version": 1}).to_string()
    }

    fn rec(kind: &str, channel: &str, check: &str, lesson: &str, ms: i64) -> String {
        let o = Outcome {
            kind: kind.into(),
            session: S.into(),
            lessons: vec![lesson.into()],
            ms,
            channel: channel.into(),
            check: check.into(),
            judge: 3,
            dur_ms: if kind == outcome::GRADED { 100 } else { 0 },
            rel: if kind == outcome::ASKED && channel == "early" { vec![1.0] } else { Vec::new() },
            ..Default::default()
        };
        serde_json::to_string(&o).unwrap()
    }

    /// A store with one live delivery of L1 (check C1, pool-logged, `up`) and one early delivery of L4
    /// (check E1, on topic Orion, `never`); L2 and L3 are filler.
    fn store(name: &str) -> PathBuf {
        let d = tmp(name);
        let lessons = [
            lesson("L1", &format!("{WORDS}?"), &[]),
            lesson("L2", "unrelated filler about cooking pasta recipes", &[]),
            lesson("L3", "gardening tomatoes watering schedule", &[]),
            lesson("L4", "orion widget cache invalidation timing checked?", &["Orion"]),
        ];
        std::fs::write(d.join("lessons.jsonl"), lessons.join("\n") + "\n").unwrap();
        let outcomes = [
            rec(outcome::ASKED, "early", "E1", "L4", 3000),
            rec(outcome::NOT_ARISEN, "early", "E1", "L4", 3100),
            rec(outcome::GRADED, "live", "C1", "L1", 5000),
            rec(outcome::ASKED, "live", "C1", "L1", 5200),
            rec(outcome::CHANGED, "live", "C1", "L1", 5300),
        ];
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        write_pool(&d);
        let ctx =
            format!("prompt about the orion widget cache invalidation timing\n#borg-topic Orion\n#borg-early L4 @E1\nwork: {WORDS}\n#borg-checking @C1\n");
        std::fs::write(crate::hook::state_file_in(&d.join("state"), S), ctx).unwrap();
        std::fs::write(crate::hook::state_file_in(&d.join("state"), S).with_extension("edits"), "#borg-proposal C1 done with the work\n").unwrap();
        d
    }

    /// C1's pool row: L1, L2 and L3 eligible at their current wording.
    fn write_pool(d: &Path) {
        let ver = |id: &str| conscience::load_unweighted(&d.join("lessons.jsonl"), None).into_iter().find(|c| c.id == id).unwrap().ver();
        let row = serde_json::json!({
            "v": 1, "check": "C1", "session": S, "ms": 5000, "failed": false, "budget": 12000, "s": 0.15,
            "ids": ["L1", "L2", "L3"], "ver": [ver("L1"), ver("L2"), ver("L3")], "role": [1, 1, 1],
            "w": [1.0, 1.0, 1.0], "trust": [0.5, 0.5, 0.5], "flags": [0, 0, 0],
        });
        std::fs::write(d.join("pools.jsonl"), format!("{row}\n")).unwrap();
    }

    /// `store(name)` with lesson `id`'s line replaced by `line` (C1's pool row follows).
    fn store_with(name: &str, lines: &[(&str, String)]) -> PathBuf {
        let d = store(name);
        let text = std::fs::read_to_string(d.join("lessons.jsonl")).unwrap();
        let swapped: Vec<String> = text
            .lines()
            .map(|l| {
                let id = serde_json::from_str::<serde_json::Value>(l).unwrap()["id"].as_str().unwrap().to_string();
                lines.iter().find(|(i, _)| *i == id).map_or_else(|| l.to_string(), |(_, n)| n.clone())
            })
            .collect();
        std::fs::write(d.join("lessons.jsonl"), swapped.join("\n") + "\n").unwrap();
        write_pool(&d);
        d
    }

    /// Every lesson of `d` as its own (identity) candidate.
    /// Every lesson held as of `to_ms` (None: now) with itself as its one candidate.
    fn identity(d: &Path, to_ms: Option<i64>) -> HashMap<String, Probed> {
        conscience::load_store_unweighted(&d.join("lessons.jsonl"), to_ms)
            .into_iter()
            .map(|c| {
                let base = c.ver();
                (c.id.clone(), Probed { base, candidates: vec![Candidate { question: c.question, facets: c.facets, consequence: c.consequence }] })
            })
            .collect()
    }

    /// `asked` with each lesson's current wording as its base ("" for one the store does not hold).
    fn probed(d: &Path, asked: Vec<(&str, Vec<Candidate>)>) -> HashMap<String, Probed> {
        let now: HashMap<String, String> =
            conscience::load_store_unweighted(&d.join("lessons.jsonl"), None).into_iter().map(|c| (c.id.clone(), c.ver())).collect();
        asked.into_iter().map(|(id, candidates)| (id.to_string(), Probed { base: now.get(id).cloned().unwrap_or_default(), candidates })).collect()
    }

    fn cand(question: &str, facets: &[&str]) -> Candidate {
        Candidate { question: question.into(), facets: facets.iter().map(|f| (*f).to_string()).collect(), consequence: String::new() }
    }

    const ALL: Window = Window { from_ms: 0, to_ms: i64::MAX };

    /// A rewrite of lesson `id` of the store `d` from its current wording.
    fn rewrite(d: &Path, id: &str, question: &str) -> Rewrite {
        let base = conscience::load_unweighted(&d.join("lessons.jsonl"), None).into_iter().find(|c| c.id == id).map(|c| c.ver()).unwrap_or_default();
        Rewrite { question: question.into(), consequence: String::new(), base, facets: None, direction: None }
    }

    #[test]
    fn identity_rewrites_reach_every_delivery_in_both_arms() {
        let d = store("identity");
        let rewrites: HashMap<String, Rewrite> = conscience::load_unweighted(&d.join("lessons.jsonl"), None)
            .into_iter()
            .map(|c| (c.id.clone(), Rewrite { base: c.ver(), question: c.question, consequence: c.consequence, facets: None, direction: None }))
            .collect();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!((r.pooled.labelled, r.pooled.reached_a, r.pooled.fidelity), (2, 2, Some(1.0)), "{r}");
        let (never, up) = (r.pooled.never.clone().unwrap(), r.pooled.up.clone().unwrap());
        assert_eq!((never.mean, never.lo, never.hi, up.mean, up.lo, up.hi), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!((r.pooled.extra_b, r.pooled.lost_b), (0, 0));
        let channels: Vec<Channel> = r.pooled.by_channel.iter().flatten().map(|c| c.channel).collect();
        assert_eq!(channels, [Channel::Early, Channel::Live], "{r}");
        assert!(r.to_string().contains("level probe, A never delivered early vs A, early deliveries (reported) never: reach A 1.000 -> B 0.000"), "{r}");
        assert!(r.stores[0].unreproducible.is_empty(), "{:?}", r.stores[0].unreproducible);
        assert_eq!(r.stores[0].diagnostics.pool_shown_same, 1);
        assert_eq!((r.stores[0].diagnostics.early_rel, r.stores[0].diagnostics.early_rel_same), (1, 1));
        // The primary bar needs B below A on `never`: an identity rewrite never passes it.
        assert_eq!(r.verdict, Verdict::Fail);
        assert!(r.to_string().starts_with("wording replay, tier 1"));
    }

    #[test]
    fn a_rewrite_without_shared_words_is_reached_by_a_and_not_by_b() {
        let d = store("disjoint");
        let rewrites: HashMap<String, Rewrite> =
            [("L1".to_string(), rewrite(&d, "L1", "zulu yankee xray whiskey?")), ("L4".to_string(), rewrite(&d, "L4", "zulu yankee xray whiskey?"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!(r.pooled.fidelity, Some(1.0), "{r}");
        let early = r.pooled.channels.iter().find(|c| c.channel == Channel::Early).unwrap();
        assert_eq!((early.labelled, early.reached_a), (1, 1));
        let (never, up) = (r.pooled.never.clone().unwrap(), r.pooled.up.clone().unwrap());
        // Early: L4 no longer matches its topic. Live: L1 was the turn's only match, so the gate skips.
        assert_eq!((never.reach_a, never.reach_b, never.mean), (1.0, 0.0, -1.0));
        assert_eq!((up.reach_a, up.reach_b, up.mean), (1.0, 0.0, -1.0));
        assert!(never.hi < 0.0 && up.lo < HARM);
        assert_eq!(r.verdict, Verdict::Fail);
    }

    #[test]
    fn no_labelled_delivery_is_not_run() {
        let d = store("none");
        let rewrites: HashMap<String, Rewrite> = [("L9".to_string(), rewrite(&d, "L9", "anything"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!((r.pooled.labelled, r.pooled.fidelity, r.verdict), (0, None, Verdict::NotRun));
        assert_eq!(r.reason, "no labelled deliveries");
        // After the cutoff nothing is labelled either.
        let all: HashMap<String, Rewrite> = [("L1".to_string(), rewrite(&d, "L1", "x"))].into();
        assert_eq!(replay(&d, &all, 10_000).unwrap().verdict, Verdict::NotRun);
    }

    #[test]
    fn a_missing_store_is_an_error() {
        let d = tmp("missing");
        assert!(matches!(replay(&d.join("nowhere"), &HashMap::new(), 0), Err(ReplayError::NoStore(_))));
    }

    #[test]
    fn the_bootstrap_is_deterministic_and_exact_on_constant_differences() {
        let groups = vec![vec![(1.0, 1.0), (0.0, 1.0), (-1.0, 2.0), (-2.0, 3.0)], vec![(0.0, 1.0), (1.0, 1.0)]];
        assert_eq!(bootstrap(&groups), bootstrap(&groups));
        let (lo, hi) = bootstrap(&groups);
        assert!(lo < hi);
        assert_eq!(bootstrap(&[vec![(-1.0, 1.0), (-2.0, 2.0)]]), (-1.0, -1.0));
    }

    #[test]
    fn low_fidelity_blocks_the_readout() {
        let unit = |a: bool| Unit { session: 0, lesson: 0, channel: Channel::Live, class: Class::Never, ok: true, stale: false, a, b: a, direction: None };
        let units = vec![unit(true), unit(false), unit(false)];
        let judged = judged_of(&channel_rows(units.iter()));
        assert!(judged.is_empty());
        let (verdict, reason) = decide(&readout(&[&units], &judged, 0, 0));
        assert_eq!(verdict, Verdict::NotRun);
        assert!(reason.starts_with("no channel's fidelity reaches 0.80 (live 0.333)"), "{reason}");
    }

    #[test]
    fn early_inputs_cut_before_the_topic_line() {
        let ctx = "a\nb\n#borg-topic Orion,Vega\n#borg-early L4 @E1\nc\n";
        let (context, topics) = early_inputs(ctx, "E1").unwrap();
        assert_eq!((context, topics), ("a\nb\n", vec!["Orion".to_string(), "Vega".to_string()]));
        assert_eq!(early_inputs("#borg-early L4 @E1\n", "E1"), Err(Unreproducible::NoTopic));
        assert_eq!(early_inputs("x\n", "E1"), Err(Unreproducible::NoMarker));
    }

    /// The identity run on a real store copy (`BORG_WORDING_STORE`): every lesson rewritten to its own
    /// latest text, the cutoff at the 70% time point of the store's non-placebo verdicts.
    #[test]
    #[ignore = "reads a real store copy named by BORG_WORDING_STORE"]
    fn real_store_identity() {
        let Some(home) = std::env::var_os("BORG_WORDING_STORE").map(PathBuf::from) else { return };
        let lessons = home.join("lessons.jsonl");
        let rewrites: HashMap<String, Rewrite> = conscience::load_store_unweighted(&lessons, None)
            .into_iter()
            .map(|c| (c.id.clone(), Rewrite { base: c.ver(), question: c.question, consequence: c.consequence, facets: None, direction: None }))
            .collect();
        let mut ms: Vec<i64> = outcome::read(&home.join("outcomes.jsonl"))
            .into_iter()
            .filter(|o| label_of(&o.kind).is_some() && o.channel != outcome::PLACEBO)
            .map(|o| o.ms)
            .collect();
        ms.sort_unstable();
        // BORG_WORDING_CUTOFF (ms) overrides the 70% split: 0 replays the whole history.
        let split = ms.get(ms.len() * 7 / 10).copied().unwrap_or(0);
        let cutoff = std::env::var("BORG_WORDING_CUTOFF").ok().and_then(|v| v.parse().ok()).unwrap_or(split);
        let r = replay(&home, &rewrites, cutoff).unwrap();
        println!("{r}");
        if let Some(out) = std::env::var_os("BORG_WORDING_OUT") {
            std::fs::write(out, serde_json::to_string_pretty(&r).unwrap()).unwrap();
        }
    }

    #[test]
    fn options_follow_their_store() {
        let (stores, json) = parse_args(&["--store", "a", "--before", "5", "--store", "b", "--copied-from", "a", "--json"]).unwrap();
        assert!(json);
        assert_eq!(stores, vec![StoreArg { dir: "a", before: Some(5), copied_from: None }, StoreArg { dir: "b", before: None, copied_from: Some("a") }]);
        assert_eq!(parse_args(&["--before", "5", "--store", "a"]), Err(ArgsError::Orphan("--before".into())), "an option before any store");
        assert_eq!(parse_args(&[]), Err(ArgsError::NoStore));
        assert_eq!(parse_args(&["--store"]), Err(ArgsError::Missing("--store".into())));
        assert_eq!(parse_args(&["--store", "a", "--x", "1"]), Err(ArgsError::Unknown("--x".into())));
        assert_eq!(parse_args(&["--store", "a", "--before", "soon"]), Err(ArgsError::Number("soon".into())));
    }

    /// A delivery whose check read an older wording than the rewrite's base is not swapped (the live
    /// arm's rule), is left out of the clauses and counted per class; the fidelity anchor still counts it.
    #[test]
    fn a_stale_delivery_is_not_swapped_and_not_in_the_clauses() {
        let d = store("stale");
        // L1 gets a second wording after the check: the pool row names v1, the rewrite's base is v2.
        let v2 = serde_json::json!({"id": "L1", "origin_ms": 1000, "question": format!("{WORDS} again?"), "consequence": "", "version": 2}).to_string();
        let mut text = std::fs::read_to_string(d.join("lessons.jsonl")).unwrap();
        text.push_str(&format!("{v2}\n"));
        std::fs::write(d.join("lessons.jsonl"), text).unwrap();
        let l1 = rewrite(&d, "L1", "zulu yankee xray whiskey?");
        assert!(l1.base.starts_with("L1@v2#"), "{}", l1.base);
        let rewrites: HashMap<String, Rewrite> = [("L1".to_string(), l1), ("L4".to_string(), rewrite(&d, "L4", "zulu yankee xray whiskey?"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!((r.pooled.labelled, r.pooled.reached_a, r.pooled.fidelity), (2, 2, Some(1.0)), "{r}");
        assert_eq!(r.pooled.stale, Stale { never: 0, up: 1 }, "{r}");
        assert_eq!(r.pooled.up, None, "the only `up` delivery is stale: that clause cannot be computed");
        assert_eq!(r.pooled.never.as_ref().map(|n| (n.n, n.reach_b)), Some((1, 0.0)), "the fresh one is swapped");
        assert_eq!(r.verdict, Verdict::NotRun);
        assert!(r.to_string().contains("stale (read another wording than the rewrite's base; left out of both): never 0, up 1"), "{r}");
        // The swap rule itself: only a lesson at the rewrite's base takes it.
        let c = Challenge { id: "L1".into(), question: "old?".into(), ..Challenge::default() };
        let at = |base: String| {
            swapped(
                std::slice::from_ref(&c),
                &[("L1".to_string(), Rewrite { question: "new?".into(), consequence: String::new(), base, facets: None, direction: None })].into(),
                |_| true,
            )
        };
        assert_eq!(at(c.ver())[0].question, "new?");
        assert_eq!(at("L1@v9#00".into())[0].question, "old?", "another wording keeps A's text");
    }

    /// Without a judged channel the JSON gives no clause, as the text prints none.
    #[test]
    fn json_nulls_the_clauses_below_the_anchor() {
        let d = store("blind");
        std::fs::write(d.join("pools.jsonl"), "").unwrap(); // C1 is unreproducible: live 0/1
        let ctx = crate::hook::state_file_in(&d.join("state"), S);
        let early_gone = std::fs::read_to_string(&ctx).unwrap().replace("#borg-early L4 @E1\n", "");
        std::fs::write(&ctx, early_gone).unwrap(); // E1 is unreproducible: early 0/1
        let rewrites: HashMap<String, Rewrite> = [("L1".to_string(), rewrite(&d, "L1", "x")), ("L4".to_string(), rewrite(&d, "L4", "x"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!((r.pooled.fidelity, r.verdict, r.pooled.judged.is_empty()), (Some(0.0), Verdict::NotRun, true));
        let v = serde_json::to_value(&r).unwrap();
        for readout in [&v["pooled"], &v["stores"][0]["readout"]] {
            assert!(readout["never"].is_null() && readout["up"].is_null(), "{readout}");
            assert!(readout["by_channel"].is_null() && readout["by_direction"].is_null() && readout["level"].is_null(), "{readout}");
            assert_eq!((readout["extra_b"].as_u64(), readout["stale"]["up"].as_u64()), (Some(0), Some(0)), "{readout}");
        }
        assert!(!r.to_string().contains("(reported)"), "{r}");
        assert!(!r.to_string().contains("never (primary"), "{r}");
    }

    /// The replay's default cutoff is the reword command's, with and without a copied prefix; with
    /// variants it is the cutoff they record, which `--before` may only repeat.
    #[test]
    fn the_cutoff_is_the_reword_split_and_then_the_recorded_one() {
        let d = store("cutoff");
        let other = tmp("cutoff-other");
        // Ten verdicts at 10000..10009 after the store's own; the first five lines are the other store's too.
        let mut log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
        for i in 0..10 {
            log.push_str(&format!("{}\n", rec(outcome::NOT_ARISEN, "stop", &format!("K{i}"), "L2", 10_000 + i)));
        }
        std::fs::write(d.join("outcomes.jsonl"), &log).unwrap();
        std::fs::write(other.join("outcomes.jsonl"), log.lines().take(5).collect::<Vec<_>>().join("\n") + "\n").unwrap();
        let other_dir = other.to_str().unwrap();
        let arg = |copied_from| StoreArg { dir: d.to_str().unwrap(), before: None, copied_from };
        // The store's 12 verdicts: 3100, 5300, 10000..10009; the 70% time point is the 9th (index 8).
        let reword = |copied: Option<&str>| crate::variants::split_of(&log, copied.map(|o| crate::variants::log_in(Path::new(o))).as_deref(), None);
        assert_eq!(reword(None), crate::variants::Split { skip: 0, before: Some(10_006) });
        assert_eq!(reword(Some(other_dir)), crate::variants::Split { skip: 5, before: Some(10_007) }, "3100 and 5300 are left out with their copied lines");
        assert_eq!(rewrites_of(&arg(None)).unwrap().2, 10_006);
        assert_eq!(rewrites_of(&arg(Some(other_dir))).unwrap().2, 10_007);
        // A variant records its run's cutoff: the replay takes it, refuses another --before.
        let base = rewrite(&d, "L1", "x").base;
        let line = |before: Option<i64>| {
            let mut v = serde_json::json!({"id": "L1", "base": base, "question": "Before x, has y been considered?", "ms": 1, "copied": false, "attempt": crate::variants::ATTEMPT});
            if let Some(b) = before {
                v["before"] = b.into();
            }
            v.to_string()
        };
        std::fs::write(d.join("variants.jsonl"), line(Some(4000)) + "\n").unwrap();
        assert_eq!(rewrites_of(&arg(None)).unwrap().2, 4000);
        assert_eq!(rewrites_of(&StoreArg { before: Some(4000), ..arg(None) }).unwrap().2, 4000);
        let refused = rewrites_of(&StoreArg { before: Some(10_006), ..arg(None) }).unwrap_err();
        assert!(matches!(refused, LoadError::Mismatch { given: 10_006, recorded: 4000, .. }), "{refused}");
        std::fs::write(d.join("variants.jsonl"), [line(Some(4000)), line(Some(4100))].join("\n") + "\n").unwrap();
        // Two lines of one lesson: only the latest is open, so one cutoff; two open lessons must agree.
        assert_eq!(rewrites_of(&arg(None)).unwrap().2, 4100);
        let l4 = serde_json::json!({"id": "L4", "base": rewrite(&d, "L4", "x").base, "question": "Before z, has w been considered?", "ms": 1, "before": 4200, "attempt": crate::variants::ATTEMPT})
            .to_string();
        std::fs::write(d.join("variants.jsonl"), [line(Some(4000)), l4].join("\n") + "\n").unwrap();
        assert!(matches!(rewrites_of(&arg(None)), Err(LoadError::Differs { a: 4000, b: 4200, .. })));
        std::fs::write(d.join("variants.jsonl"), line(None) + "\n").unwrap();
        let unrecorded = rewrites_of(&arg(None)).unwrap_err();
        assert!(matches!(unrecorded, LoadError::Unrecorded(_)), "{unrecorded}");
        assert!(unrecorded.to_string().contains("remove its line from variants.jsonl, then reword"), "re-running alone never fixes it: {unrecorded}");
        let _ = std::fs::remove_dir_all(other);
    }

    #[test]
    fn lesson_rows_split_the_pooled_units_per_lesson() {
        let mut t = Tally::default();
        let (x, y) = (t.lesson("X"), t.lesson("Y"));
        assert_eq!((t.lesson("X"), x, y), (0, 0, 1), "one index per id");
        let u = |lesson: usize, class: Class, ok: bool, stale: bool, a: bool, b: bool| Unit {
            session: 0,
            lesson,
            channel: Channel::Live,
            class,
            ok,
            stale,
            a,
            b,
            direction: None,
        };
        t.units = vec![
            u(x, Class::Never, true, false, true, false),
            u(x, Class::Up, true, false, true, true),
            u(x, Class::Up, true, true, true, false),
            u(y, Class::Never, false, false, false, false),
            u(y, Class::Up, true, false, false, true),
        ];
        t.moved.insert(("Z".into(), vec![Channel::Live]), (2, 1));
        t.moved.insert(("Z".into(), vec![Channel::Queued]), (5, 5));
        t.moved.insert(("Z".into(), vec![Channel::Live, Channel::Queued]), (7, 7));
        t.units.push(Unit { channel: Channel::Queued, ..u(y, Class::Up, true, false, true, true) });
        let rows = lesson_rows(&t, &[Channel::Live]);
        assert_eq!(rows["X"].never, Reach { n: 1, a: 1, b: 0, lost: 1, gained: 0 });
        assert_eq!(rows["X"].up, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, "a stale unit is left out, as in the clauses");
        assert_eq!(rows["Y"].never, Reach::default(), "an unreproduced unit is left out");
        assert_eq!(rows["Y"].up, Reach { n: 1, a: 0, b: 1, lost: 0, gained: 1 });
        assert_eq!(
            (rows["Z"].extra_b, rows["Z"].lost_b, rows["Z"].up.n),
            (2, 1, 0),
            "moved reaches of an unlabelled lesson, at checks whose every channel is judged only"
        );
    }

    #[test]
    fn score_reads_only_its_window() {
        let d = store("window");
        let none = probed(&d, vec![("L1", vec![]), ("L4", vec![])]);
        let chans = |w: Window| score(&d, w, &none).unwrap().channels.iter().map(|c| c.channel).collect::<Vec<_>>();
        // E1 is asked at 3000, C1 at 5200: `from` counts, `to` does not.
        assert_eq!(chans(Window { from_ms: 0, to_ms: 4000 }), [Channel::Early]);
        assert_eq!(chans(Window { from_ms: 4000, to_ms: 6000 }), [Channel::Live]);
        assert_eq!(chans(Window { from_ms: 5200, to_ms: 5201 }), [Channel::Live]);
        assert_eq!(chans(Window { from_ms: 0, to_ms: 3000 }), []);
        assert_eq!(chans(ALL), [Channel::Early, Channel::Live]);
        let early = score(&d, Window { from_ms: 0, to_ms: 4000 }, &none).unwrap();
        assert_eq!((early.lessons["L4"].a.never, early.lessons["L1"].a.up), (Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, Reach::default()));
        // The readout's window is `(cutoff, ∞)`.
        let rewrites: HashMap<String, Rewrite> = [("L1".to_string(), rewrite(&d, "L1", "x")), ("L4".to_string(), rewrite(&d, "L4", "x"))].into();
        assert_eq!((Window::after(3000).contains(3000), Window::after(3000).contains(3001)), (false, true));
        assert_eq!(replay(&d, &rewrites, 3000).unwrap().pooled.labelled, 1);
        assert_eq!(replay(&d, &rewrites, 2999).unwrap().pooled.labelled, 2);
    }

    #[test]
    fn an_identity_candidate_scores_exactly_as_the_stored_wording() {
        let d = store("score-identity");
        let s = score(&d, ALL, &identity(&d, None)).unwrap();
        assert_eq!(s.judged, [Channel::Early, Channel::Live], "{:?}", s.channels);
        assert!(s.unreproducible.is_empty(), "{:?}", s.unreproducible);
        for (id, l) in &s.lessons {
            assert_eq!(l.candidates, [l.a], "{id}");
            assert_eq!(l.base, rewrite(&d, id, "x").base);
        }
        assert_eq!(
            (s.lessons["L1"].a.up, s.lessons["L4"].a.never),
            (Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 })
        );
        // L1's question is the work's twenty words: all of them matched; L4's delivery is `never`.
        assert_eq!(s.lessons["L1"].matched.len(), 20, "{:?}", s.lessons["L1"].matched);
        assert!(s.lessons["L4"].matched.is_empty());
    }

    #[test]
    fn a_candidate_without_the_only_matched_word_loses_its_up_delivery() {
        // L4 comes early on one word of the work ("widget"), and its point arose there.
        let d = store_with("one-word", &[("L4", lesson("L4", "widget zeppelin xylophone?", &["Orion"]))]);
        let log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
        let (never, up) = (rec(outcome::NOT_ARISEN, "early", "E1", "L4", 3100), rec(outcome::CHANGED, "early", "E1", "L4", 3100));
        std::fs::write(d.join("outcomes.jsonl"), log.replace(&never, &up)).unwrap();
        let map = probed(&d, vec![("L4", vec![cand("zeppelin xylophone quartz?", &[]), cand("widget quartz?", &[])])]);
        let l4 = &score(&d, ALL, &map).unwrap().lessons["L4"];
        assert_eq!(l4.matched, ["widget"]);
        assert_eq!(l4.a.up, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 });
        assert_eq!(l4.candidates[0].up, Reach { n: 1, a: 1, b: 0, lost: 1, gained: 0 }, "without `widget` it does not come");
        assert_eq!(l4.candidates[1].up, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, "keeping it, it does");
    }

    #[test]
    fn a_facets_swap_moves_early_reach_where_a_question_only_swap_does_not() {
        // L4 comes early through its facet alone.
        let l4 = serde_json::json!({"id": "L4", "origin_ms": 1000, "question": "zulu yankee whiskey?", "consequence": "", "scope": ["Orion"],
            "facets": ["orion widget cache invalidation timing"], "version": 1});
        let d = store_with("facets", &[("L4", l4.to_string())]);
        let kept = ["orion widget cache invalidation timing"];
        let map = probed(&d, vec![("L4", vec![cand("xray quebec?", &kept), cand("xray quebec?", &["zulu tango"])])]);
        let l4 = &score(&d, ALL, &map).unwrap().lessons["L4"];
        assert_eq!(l4.a.never, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 });
        assert_eq!(l4.candidates[0].never.b, 1, "the question alone does not move it");
        assert_eq!(l4.candidates[1].never.b, 0, "its facets do");
        // The readout swaps facets too when the rewrite gives them; None keeps the stored ones.
        let at = |facets: Option<Vec<String>>| {
            let r = Rewrite { facets, ..rewrite(&d, "L4", "xray quebec?") };
            replay(&d, &[("L4".to_string(), r)].into(), 0).unwrap().stores[0].lessons["L4"].never
        };
        assert_eq!(at(None).b, 1);
        assert_eq!(at(Some(vec!["zulu tango".into()])).b, 0);
    }

    #[test]
    fn the_level_probe_drops_early_reaches_only() {
        let d = store("no-early");
        let s = score(&d, ALL, &identity(&d, None)).unwrap();
        assert_eq!(s.lessons["L4"].no_early.never, Reach { n: 1, a: 1, b: 0, lost: 1, gained: 0 }, "early");
        assert_eq!(s.lessons["L1"].no_early.up, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, "live is unchanged");
        assert_eq!(s.lessons["L1"].no_early, s.lessons["L1"].a);
    }

    #[test]
    fn one_lessons_candidate_never_moves_another_lessons_units() {
        // C1 also delivers L2, which matches weakly: L1 (the work's twenty words) keeps the gate open.
        let d = store_with("one-at-a-time", &[("L2", lesson("L2", "november xylophone zeppelin?", &[]))]);
        let mut log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
        log.push_str(&format!("{}\n{}\n", rec(outcome::ASKED, "live", "C1", "L2", 5200), rec(outcome::NOT_ARISEN, "live", "C1", "L2", 5300)));
        std::fs::write(d.join("outcomes.jsonl"), log).unwrap();
        let disjoint = "zulu yankee xray whiskey?";
        let mut map = identity(&d, None);
        if let Some(l1) = map.get_mut("L1") {
            l1.candidates = vec![cand(disjoint, &[])];
        }
        let s = score(&d, ALL, &map).unwrap();
        assert_eq!(s.lessons["L1"].candidates[0].up, Reach { n: 1, a: 1, b: 0, lost: 1, gained: 0 });
        assert_eq!(s.lessons["L2"].a.never, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 });
        assert_eq!(s.lessons["L2"].candidates, [s.lessons["L2"].a], "L1's candidate is not in L2's ranking");
        // Both swapped in one ranking (the readout's arm B), the gate skips and L2 is lost too.
        let both: HashMap<String, Rewrite> =
            [("L1".to_string(), rewrite(&d, "L1", disjoint)), ("L2".to_string(), rewrite(&d, "L2", "november xylophone zeppelin?"))].into();
        assert_eq!(replay(&d, &both, 0).unwrap().stores[0].lessons["L2"].never, Reach { n: 1, a: 1, b: 0, lost: 1, gained: 0 });
    }

    #[test]
    fn a_channel_below_the_anchor_is_reported_not_judged() {
        let d = store("per-channel");
        std::fs::write(d.join("pools.jsonl"), "").unwrap(); // C1 is unreproducible: live 0/1, early 1/1
        let rewrites: HashMap<String, Rewrite> = [("L1".to_string(), rewrite(&d, "L1", "x")), ("L4".to_string(), rewrite(&d, "L4", "zulu?"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!((r.pooled.fidelity, r.pooled.judged.as_slice()), (Some(0.5), &[Channel::Early][..]));
        assert_eq!(r.pooled.channels.len(), 2, "both reported");
        assert_eq!(r.pooled.never.as_ref().map(|n| (n.n, n.reach_a, n.reach_b)), Some((1, 1.0, 0.0)), "early's clause is read");
        assert_eq!(r.pooled.up, None, "live's `up` delivery is not judged");
        assert_eq!(r.stores[0].readout.judged, [Channel::Early]);
        assert!(!r.stores[0].lessons.contains_key("L1"), "nor in the per-lesson rows");
        assert_eq!((r.verdict, r.reason.as_str()), (Verdict::NotRun, "no reproducible `up` deliveries: that clause cannot be computed"));
        let text = r.to_string();
        assert!(text.contains("early 1.000 (1/1, 1 replayable, judged)") && text.contains("live 0.000 (0/1, 0 replayable, reported)"), "{text}");
        assert!(text.contains("pooled (judged channels: early):"), "{text}");
        // `score` judges the same way.
        let s = score(&d, ALL, &identity(&d, None)).unwrap();
        assert_eq!(s.judged, [Channel::Early]);
        assert_eq!((s.lessons["L1"].a.up.n, s.lessons["L4"].a.never.n), (0, 1));
        assert_eq!(s.unreproducible.get(&Unreproducible::NoPoolRow), Some(&1));
    }

    /// The store's world and C1's pool input, as `score` builds them.
    fn c1_input(d: &Path, check: impl FnOnce(&World, &PoolInput, &SessionFiles)) {
        let pools_text = std::fs::read_to_string(crate::pools::path(d)).unwrap();
        let rows = rows(&pools_text);
        let (local, team) = outcome::team_parts(&d.join("lessons.jsonl"), outcome::on());
        let none = HashMap::new();
        let store = Store { name: "", home: d, rewrites: &none, cutoff_ms: 0 };
        let world = World::new(&store, &rows, &local, team).unwrap();
        let f = SessionFiles::read(&d.join("state"), S).unwrap().unwrap();
        let p = pool_input(&world, &rows["C1"], &f, S, "C1").unwrap();
        check(&world, &p, &f);
    }

    /// A lesson of `cs` as the parity test adds it.
    fn extra(id: &str, question: &str, scope: &[&str]) -> Challenge {
        Challenge { id: id.into(), origin_ms: 1000, question: question.into(), scope: scope.iter().map(|s| (*s).to_string()).collect(), ..Challenge::default() }
    }

    /// The ids of `cs` a check shows (`shown`), and those it refuses: the rest of `cs`, or all of them
    /// when the gate skips.
    fn split(cs: &[Challenge], shown: Option<&HashSet<String>>) -> (Option<Vec<String>>, Vec<String>) {
        let mut refused: Vec<String> = cs.iter().map(|c| c.id.clone()).filter(|id| shown.is_none_or(|s| !s.contains(id))).collect();
        refused.sort_unstable();
        let shown = shown.map(|s| {
            let mut v: Vec<String> = s.iter().cloned().collect();
            v.sort_unstable();
            v
        });
        (shown, refused)
    }

    /// A probe ranked from the parts a check keeps (`PoolIndex`, `EarlyIndex`) shows and refuses exactly
    /// what the whole pipeline does on the same lessons, for every lesson swapped, under budgets that cut
    /// the pool; and swapping back leaves the parts as a fresh index's. Each way the pipeline refuses a
    /// lesson occurs: the prefilter gate closing, the budget, a scope the work does not name, a dormant
    /// lesson below `STRONG`, a superseded lesson, one off system, and early, a lesson under `RELATIVE`
    /// × the best on-topic match.
    #[test]
    fn a_probe_from_the_kept_parts_shows_what_the_whole_pipeline_shows() {
        let d = store("kept-parts");
        let cands = [
            cand(&format!("{WORDS}?"), &[]),
            cand("zulu yankee?", &["work alpha bravo charlie"]),
            cand("", &[]),
            cand("cooking pasta recipes tomatoes", &["", "gardening tomatoes watering", "orion widget cache"]),
        ];
        let bits = |v: Vec<f64>| v.into_iter().map(f64::to_bits).collect::<Vec<_>>();
        c1_input(&d, |_, p, _| {
            let mut cs = p.cs.clone();
            let mut at = p.at.clone();
            // None shares a word with the work: the gate's best match stays L1's.
            let dormant = Challenge { dormant: true, ..extra("L6", "zulu quokka?", &[]) };
            let off = Challenge { off_system: true, ..extra("L8", "yankee pipeline?", &[]) };
            let newer = Challenge { supersedes: vec!["L3".into()], ..extra("L7", "gardening tomatoes watering schedule again", &[]) };
            // Each in the pool: out of scope (L5), dormant (L6), superseding L3 (L7), off system (L8).
            // And filler, so more lessons fall past a small budget than its tail sample shows.
            let fill = ["L13", "L14", "L15", "L16"].map(|id| (id, extra(id, &format!("filler {id} kitchen sink?"), &[])));
            for (id, c) in [("L5", extra("L5", "vega pipeline?", &["Vega"])), ("L6", dormant), ("L7", newer), ("L8", off)].into_iter().chain(fill) {
                at.insert(id, cs.len());
                cs.push(c);
            }
            let mut ix = PoolIndex::new(&cs, p);
            let one = crate::whole::cost(&cs[0]);
            // closed, passed, cut, dormant shown, dormant refused
            let n: [std::cell::Cell<usize>; 5] = Default::default();
            let add = |k: usize, yes: bool| n[k].set(n[k].get() + usize::from(yes));
            for budget in [p.budget, 2 * one, one + 1] {
                let p = PoolInput {
                    budget,
                    cs: Vec::new(),
                    context: p.context.clone(),
                    scope_text: p.scope_text.clone(),
                    at: at.clone(),
                    vector: p.vector.clone(),
                    ..*p
                };
                for i in 0..cs.len() {
                    for c in &cands {
                        with_candidate(&mut cs, &mut ix, i, c, |cs, ix| {
                            let (kept, whole) = (pool_shown_in(cs, &p, ix), pool_shown(cs, &p));
                            assert_eq!(split(cs, kept.as_ref()), split(cs, whole.as_ref()), "lesson {i}, {c:?}, budget {budget}");
                            add(0, whole.is_none());
                            let Some(shown) = whole else { return true };
                            add(1, true);
                            let ranked = conscience::rank_scoped(cs, &conscience::work_text(&p.context), &p.scope_text);
                            let eligible = crate::whole::eligible(cs, &ranked, &p.scope_text);
                            add(2, eligible.iter().any(|e| p.at.contains_key(e.id.as_str()) && !shown.contains(&e.id)));
                            for never in ["L5", "L3", "L8"] {
                                assert!(!shown.contains(never), "{never}: out of scope, superseded, off system");
                            }
                            add(3, shown.contains("L6"));
                            add(4, !shown.contains("L6"));
                            true
                        });
                    }
                }
            }
            let n = n.map(std::cell::Cell::into_inner);
            assert!(n[0] > 0 && n[1] > cs.len(), "the gate closes and opens: {n:?}");
            assert!(n[2] > 0, "a budget cuts an eligible lesson: {n:?}");
            assert!(n[3] > 0 && n[4] > 0, "the dormant lesson below STRONG is refused, recalled on a strong match: {n:?}");
            let fresh = PoolIndex::new(&cs, p);
            assert_eq!(
                (bits(ix.work.scores(0.0)), bits(ix.turn.scores(0.0)), &ix.costs),
                (bits(fresh.work.scores(0.0)), bits(fresh.turn.scores(0.0)), &fresh.costs)
            );
        });
        // Early: E1's ranking from the kept index, with a weak on-topic lesson (L9, under RELATIVE × L4's
        // match), a dormant one (L10), and one superseded (L11, by L12, which is off topic).
        let ctx = std::fs::read_to_string(crate::hook::state_file_in(&d.join("state"), S)).unwrap();
        let (context, topics) = early_inputs(&ctx, "E1").unwrap();
        let mut cs: Vec<Challenge> = conscience::load_store_unweighted(&d.join("lessons.jsonl"), None);
        cs.push(extra("L9", "orion quokka?", &["Orion"]));
        cs.push(Challenge { dormant: true, ..extra("L10", "orion widget?", &["Orion"]) });
        cs.push(extra("L11", "orion widget cache invalidation timing?", &["Orion"]));
        cs.push(Challenge { supersedes: vec!["L11".into()], ..extra("L12", "vega pipeline?", &["Vega"]) });
        let work = conscience::work_text(context);
        let mut ix = EarlyIndex::new(&cs, &work);
        let done = HashSet::new();
        // L9 refused while L4 keeps its words, L9 shown, L10 refused
        let n: [std::cell::Cell<usize>; 3] = Default::default();
        let add = |k: usize, yes: bool| n[k].set(n[k].get() + usize::from(yes));
        for i in 0..cs.len() {
            for c in &cands {
                with_candidate(&mut cs, &mut ix, i, c, |cs, ix| {
                    let (kept, whole) = (early_delivered_from(cs, &ix.ranked(cs), &topics, &done), early_delivered(cs, context, &topics, &done));
                    assert_eq!(split(cs, Some(&kept)), split(cs, Some(&whole)), "lesson {i}, {c:?}");
                    assert!(!whole.contains("L11") && !whole.contains("L12"), "superseded; off topic");
                    let l4_kept = cs.iter().find(|c| c.id == "L4").is_some_and(|c| c.question.starts_with("orion widget"));
                    add(0, l4_kept && !whole.contains("L9"));
                    add(1, whole.contains("L9"));
                    add(2, !whole.contains("L10"));
                    true
                });
            }
        }
        let n = n.map(std::cell::Cell::into_inner);
        assert!(n[0] > 0 && n[1] > 0, "L9 falls under RELATIVE x L4, and comes when L4 loses its words: {n:?}");
        assert!(n[2] > 0, "the dormant lesson below STRONG is not delivered: {n:?}");
        assert_eq!(bits(ix.work.scores(0.0)), bits(EarlyIndex::new(&cs, &work).work.scores(0.0)), "swapped back");
    }

    /// The reasons keep the strings and the order they had as strings: the JSON keys, the text and the
    /// map's order are unchanged.
    #[test]
    fn unreproducible_reasons_name_and_order_as_their_strings() {
        use Unreproducible::*;
        let all = [FailedCall, NoMarker, NoPoolRow, NoState, NoTopic, NoVersion, NotInPool, NotLoaded];
        let names = ["failed_call", "no_marker", "no_pool_row", "no_state", "no_topic", "no_version", "not_in_pool", "not_loaded"];
        for (r, n) in all.iter().zip(names) {
            assert_eq!((r.name(), r.to_string(), serde_json::to_value(r).unwrap()), (n, n.to_string(), serde_json::json!(n)));
        }
        assert!(all.windows(2).all(|w| w[0] < w[1] && w[0].name() < w[1].name()), "the enum's order is its names'");
        let map: BTreeMap<Unreproducible, usize> = all.iter().map(|r| (*r, 1)).collect();
        let keys: Vec<String> = serde_json::to_value(&map).unwrap().as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, names);
    }

    #[test]
    fn index_in_finds_an_element_by_address_only() {
        let cs = vec![Challenge { id: "a".into(), ..Challenge::default() }, Challenge { id: "b".into(), ..Challenge::default() }];
        assert_eq!((index_in(&cs, &cs[0]), index_in(&cs, &cs[1])), (Some(0), Some(1)));
        let copy = cs[1].clone();
        assert_eq!(index_in(&cs, &copy), None, "an equal lesson elsewhere is not one of them");
        assert_eq!(index_in(&cs[1..], &cs[0]), None, "before the slice");
    }

    /// One check delivers L1 live (`up`) and L2 queued (`never`), in either log order; a second queued
    /// delivery (C2, no pool row) keeps the queued channel below the anchor. Each delivery is scored on
    /// its own channel: L1's counts as live, L2's not at all, whichever of them the log names first.
    #[test]
    fn a_check_delivering_on_two_channels_scores_each_delivery_on_its_own() {
        for queued_first in [false, true] {
            let d = store(if queued_first { "two-channels-queued-first" } else { "two-channels-live-first" });
            let log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
            let live = rec(outcome::ASKED, "live", "C1", "L1", 5200);
            let queued = if queued_first {
                format!("{}\n{}\n", rec(outcome::ASKED, "queued", "C1", "L2", 5100), rec(outcome::NOT_ARISEN, "queued", "C1", "L2", 5150))
            } else {
                format!("{}\n{}\n", rec(outcome::ASKED, "queued", "C1", "L2", 5250), rec(outcome::NOT_ARISEN, "queued", "C1", "L2", 5350))
            };
            let mut log = if queued_first { log.replace(&format!("{live}\n"), &format!("{queued}{live}\n")) } else { log + &queued };
            log.push_str(&format!("{}\n{}\n", rec(outcome::ASKED, "queued", "C2", "L3", 5600), rec(outcome::NOT_ARISEN, "queued", "C2", "L3", 5700)));
            std::fs::write(d.join("outcomes.jsonl"), log).unwrap();
            let s = score(&d, ALL, &identity(&d, None)).unwrap();
            let queued_row = s.channels.iter().find(|c| c.channel == Channel::Queued).unwrap();
            assert_eq!((queued_row.labelled, queued_row.reached_a), (2, 1), "{:?}", s.channels);
            assert_eq!(s.judged, [Channel::Early, Channel::Live], "queued first: {queued_first}");
            assert_eq!(s.lessons["L1"].a.up, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, "L1 counts as live (queued first: {queued_first})");
            assert_eq!(s.lessons["L1"].candidates, [s.lessons["L1"].a]);
            assert_eq!(s.lessons["L1"].matched.len(), 20, "its matched words, on live");
            assert_eq!(s.lessons["L2"].a, Score::default(), "L2's queued delivery is not judged (queued first: {queued_first})");
        }
    }

    /// An unlabelled reach has no channel of its own: in `score` and in the readout's moved reaches it
    /// counts only at a check whose every logged channel is judged.
    #[test]
    fn an_unlabelled_reach_counts_only_where_every_channel_of_its_check_is_judged() {
        let asked: HashMap<String, Probed> = [("U".to_string(), Probed { base: String::new(), candidates: vec![Candidate::default()] })].into();
        let mut sc = Scoring::new(&asked);
        let d = |channel| Delivery { session: S, check: "C", lesson: "F", channel, class: Class::Never, ms: 0, ver: None, rel: None };
        sc.fid.reached(&d(Channel::Live), false, true, true, None);
        sc.fid.reached(&d(Channel::Queued), false, false, false, None);
        let lost = |channels: Vec<Channel>| Probe { lesson: 0, channels, class: None, stale: false, a: true, b: vec![false], no_early: true };
        sc.probes = vec![lost(vec![Channel::Live, Channel::Queued]), lost(vec![Channel::Live]), lost(vec![Channel::Live]), lost(vec![])];
        let s = sc.finish();
        assert_eq!(s.judged, [Channel::Live]);
        assert_eq!(s.lessons["U"].candidates[0].lost_b, 2, "the live-only checks count; the live-and-queued one and one without channels do not");
        let mut t = Tally::default();
        let (a, b): (HashSet<String>, HashSet<String>) = (["U".to_string()].into(), HashSet::new());
        t.extras(&[Channel::Live, Channel::Queued], ["U"].into_iter(), &a, &b);
        t.extras(&[Channel::Live], ["U"].into_iter(), &a, &b);
        assert_eq!(t.extras_on(&[Channel::Live]), (0, 1));
        assert_eq!(t.extras_on(&[Channel::Live, Channel::Queued]), (0, 2));
        assert_eq!(t.extras_on(&[]), (0, 0));
    }

    /// A lesson of several versions that no pool row logs and `Versions::at` cannot place is stale: an
    /// unlabelled probe of it is never scored, and the readout's arm B never swaps it.
    #[test]
    fn an_unplaced_version_counts_as_stale() {
        let d = store("unplaced");
        let v1 = rewrite(&d, "L1", "x").base;
        let v2 = serde_json::json!({"id": "L1", "origin_ms": 1000, "question": format!("{WORDS} again?"), "consequence": "", "version": 2}).to_string();
        let mut text = std::fs::read_to_string(d.join("lessons.jsonl")).unwrap();
        text.push_str(&format!("{v2}\n"));
        std::fs::write(d.join("lessons.jsonl"), text).unwrap();
        c1_input(&d, |world, p, _| {
            // C1's row (at 5000) logged v1; v2 is the latest: after the row, `at` cannot say which was live.
            assert!(world.derived("L1", 4000, None), "before the row: the first version, seen after");
            assert!(!world.derived("L1", 6000, None), "after the row: v1 seen, v2 the latest");
            assert!(world.derived("L1", 6000, Some(&v1)), "a logged version places it");
            assert!(!world.derived("L1", 6000, Some("L1@v9#00")), "a logged version not stored does not");
            assert!(world.derived("L2", 6000, None), "a lesson of one version is placed");
            let asked: HashMap<String, Probed> =
                [("L1".to_string(), Probed { base: p.cs.iter().find(|c| c.id == "L1").unwrap().ver(), candidates: vec![Candidate::default()] })].into();
            let mut sc = Scoring::new(&asked);
            let mut cs = p.cs.clone();
            let i = cs.iter().position(|c| c.id == "L1").unwrap();
            let mut ix = EarlyIndex::new(&cs, "");
            let target = |derived| Target { i, k: 0, class: None, channel: None, derived };
            let reach = |_: &[Challenge], _: &EarlyIndex, _: &str| true;
            assert!(!sc.probe(&mut cs, &mut ix, target(false), &[Channel::Live], &HashSet::new(), &reach), "unplaced: stale");
            assert!(sc.probes.is_empty(), "an unlabelled stale probe is not kept");
            assert!(sc.probe(&mut cs, &mut ix, target(true), &[Channel::Live], &HashSet::new(), &reach));
            assert_eq!(sc.probes.len(), 1);
            let r: HashMap<String, Rewrite> = [("L1".to_string(), Rewrite { base: cs[i].ver(), ..rewrite(&d, "L1", "new?") })].into();
            assert_eq!(swapped(&cs, &r, |_| false)[i].question, cs[i].question, "B keeps an unplaced lesson's text");
            assert_eq!(swapped(&cs, &r, |_| true)[i].question, "new?");
        });
    }

    /// `rec` with the version the record logged for its lesson (hook.rs `record_delivery`, `ver`).
    fn rec_ver(kind: &str, channel: &str, check: &str, lesson: &str, ms: i64, ver: &str) -> String {
        let mut v: serde_json::Value = serde_json::from_str(&rec(kind, channel, check, lesson, ms)).unwrap();
        v["ver"] = serde_json::json!([ver]);
        v.to_string()
    }

    /// C1's pool row with lesson `id` logged at version `ver` (the others at their current wording).
    fn write_pool_with(d: &Path, id: &str, ver: &str) {
        write_pool(d);
        let mut row: serde_json::Value = serde_json::from_str(std::fs::read_to_string(d.join("pools.jsonl")).unwrap().trim()).unwrap();
        let i = row["ids"].as_array().unwrap().iter().position(|x| x == id).unwrap();
        row["ver"][i] = ver.into();
        std::fs::write(d.join("pools.jsonl"), format!("{row}\n")).unwrap();
    }

    /// Placement, per branch: a logged version the store holds places the lesson; one it does not hold
    /// never does, even when `Versions::at` could derive one (a single stored version); without a logged
    /// version, `Versions::at` decides. A lesson the pool logged at an unknown version is stale: arm B
    /// never swaps it and its reach never counts as moved, in the readout and in `score`.
    #[test]
    fn a_logged_version_the_store_lacks_never_places_the_lesson() {
        let d = store("unknown-logged");
        // C1 labels L2 (live, never); L1, the turn's only match, is unlabelled there.
        let outcomes = [
            rec(outcome::ASKED, "early", "E1", "L4", 3000),
            rec(outcome::NOT_ARISEN, "early", "E1", "L4", 3100),
            rec(outcome::GRADED, "live", "C1", "L2", 5000),
            rec(outcome::ASKED, "live", "C1", "L2", 5200),
            rec(outcome::NOT_ARISEN, "live", "C1", "L2", 5300),
        ];
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        write_pool_with(&d, "L1", "L1@v9#00");
        let l2 = rewrite(&d, "L2", "x").base;
        c1_input(&d, |world, _, _| {
            assert!(world.derived("L2", 4900, Some(&l2)), "Some(stored): placed");
            assert!(!world.derived("L1", 4900, Some("L1@v9#00")), "Some(not stored): not placed, though L1 has one version");
            assert!(world.derived("L1", 4900, None), "None, `at` derives the only version: placed");
            assert!(!world.derived("L9", 4900, None), "None, `at` derives none: not placed");
        });
        let disjoint = "zulu yankee xray whiskey?";
        // Swapped, L1 would close the gate: L2 lost, L1's own reach dropped.
        let rewrites: HashMap<String, Rewrite> =
            [("L1".to_string(), rewrite(&d, "L1", disjoint)), ("L2".to_string(), rewrite(&d, "L2", "unrelated filler about cooking pasta recipes"))].into();
        let r = replay(&d, &rewrites, 0).unwrap();
        assert_eq!(r.stores[0].lessons["L2"].never, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 }, "{r}");
        assert_eq!((r.pooled.extra_b, r.pooled.lost_b), (0, 0), "{r}");
        let map = probed(&d, vec![("L1", vec![cand(disjoint, &[])]), ("L2", vec![cand("unrelated filler about cooking pasta recipes", &[])])]);
        let s = score(&d, ALL, &map).unwrap();
        assert_eq!(s.lessons["L1"].candidates[0], Score::default(), "an unplaced unlabelled lesson is never probed");
        assert_eq!(s.lessons["L2"].a.never, Reach { n: 1, a: 1, b: 1, lost: 0, gained: 0 });
    }

    /// An early delivery that logged a version the store does not hold is missed (`no_version`), never
    /// placed at one `Versions::at` derives, as on the pool path (`World::derived`).
    #[test]
    fn an_early_delivery_at_an_unstored_version_is_missed() {
        let d = store("early-unknown");
        let log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
        let asked = rec(outcome::ASKED, "early", "E1", "L4", 3000);
        assert!(log.contains(&asked));
        let mut v: serde_json::Value = serde_json::from_str(&asked).unwrap();
        v["ver"] = serde_json::json!(["L4@v9#00"]);
        std::fs::write(d.join("outcomes.jsonl"), log.replace(&asked, &v.to_string())).unwrap();
        let s = score(&d, ALL, &identity(&d, None)).unwrap();
        assert_eq!(s.unreproducible.get(&Unreproducible::NoVersion), Some(&1), "{:?}", s.unreproducible);
        assert_eq!(s.lessons["L4"].a.never.n, 0, "not scored at a derived version");
    }

    /// `at_version` sets every field a stored line can differ in, one at a time, so `c.ver()` is the
    /// line's and the ranking reads the line's facets and scope, even when the version, question and
    /// consequence agree.
    #[test]
    fn at_version_copies_every_field_of_the_line() {
        let c = Challenge {
            id: "L".into(),
            version: 1,
            question: "q?".into(),
            consequence: "c".into(),
            situations: vec!["now".into()],
            facets: vec!["now".into()],
            scope: vec!["Now".into()],
            overrides: "now".into(),
            ..Challenge::default()
        };
        let lines = [
            Challenge { situations: vec!["then".into()], ..c.clone() },
            Challenge { facets: vec!["then".into()], ..c.clone() },
            Challenge { facets: Vec::new(), ..c.clone() },
            Challenge { scope: vec!["Then".into()], ..c.clone() },
            Challenge { overrides: "then".into(), ..c.clone() },
            Challenge { question: "then?".into(), version: 2, ..c.clone() },
        ];
        for v in &lines {
            let mut at = c.clone();
            at_version(&mut at, v);
            assert_eq!(
                (at.ver(), &at.situations, &at.facets, &at.scope, &at.overrides, &at.question, at.version),
                (v.ver(), &v.situations, &v.facets, &v.scope, &v.overrides, &v.question, v.version)
            );
        }
    }

    /// A delivery that read a line differing from the current one only in situations (same version,
    /// question and consequence) is at another wording: stale against the current base, in `score`.
    #[test]
    fn a_delivery_at_another_situations_line_is_stale() {
        let line = |situations: &str| {
            serde_json::json!({"id": "L4", "origin_ms": 1000, "question": "orion widget cache invalidation timing checked?", "consequence": "",
                "scope": ["Orion"], "situations": [situations], "version": 1})
            .to_string()
        };
        let d = store_with("situations", &[("L4", line("then"))]);
        let then = rewrite(&d, "L4", "x").base;
        let mut text = std::fs::read_to_string(d.join("lessons.jsonl")).unwrap();
        text.push_str(&format!("{}\n", line("now")));
        std::fs::write(d.join("lessons.jsonl"), text).unwrap();
        let now = rewrite(&d, "L4", "x").base;
        assert_ne!(then, now);
        let log = std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap();
        let asked = rec(outcome::ASKED, "early", "E1", "L4", 3000);
        std::fs::write(d.join("outcomes.jsonl"), log.replace(&asked, &rec_ver(outcome::ASKED, "early", "E1", "L4", 3000, &then))).unwrap();
        let l4 = &score(&d, ALL, &identity(&d, None)).unwrap().lessons["L4"];
        assert_eq!(l4.base, now);
        assert_eq!((l4.stale, l4.a.never.n), (Stale { never: 1, up: 0 }, 0), "E1 read the `then` line");
    }

    /// A facets line has the version of the line before it: `facets.jsonl` dates it. A check before the
    /// facets were written ranks without them; one after, with them; an undated facets line is taken
    /// and counted (`facets_undated`), per replayed check in the window.
    #[test]
    fn facets_count_only_once_written() {
        // L4 comes early through its facet alone; its bare line comes first.
        let bare = lesson("L4", "zulu yankee whiskey?", &["Orion"]);
        let d = store_with("facets-dated", &[("L4", bare)]);
        let with = serde_json::json!({"id": "L4", "origin_ms": 1000, "question": "zulu yankee whiskey?", "consequence": "", "scope": ["Orion"],
            "facets": ["orion widget cache invalidation timing"], "version": 1});
        let mut text = std::fs::read_to_string(d.join("lessons.jsonl")).unwrap();
        text.push_str(&format!("{with}\n"));
        std::fs::write(d.join("lessons.jsonl"), text).unwrap();
        let dated = |ms: Option<i64>| {
            let log = ms.map(|ms| format!("{}\n", serde_json::json!({"id": "L4", "version": 1, "facets": 1, "cost_usd": null, "ms": ms})));
            std::fs::write(d.join("facets.jsonl"), log.unwrap_or_default()).unwrap();
            score(&d, ALL, &identity(&d, None)).unwrap()
        };
        // E1 is at 3000.
        let after = dated(Some(4000));
        assert_eq!((after.lessons["L4"].a.never.a, after.facets_undated), (0, 0), "written after E1: E1 had no facets");
        let before = dated(Some(2000));
        assert_eq!((before.lessons["L4"].a.never.a, before.facets_undated), (1, 0), "written before E1");
        let undated = dated(None);
        assert_eq!(undated.lessons["L4"].a.never.a, 1, "undated: taken");
        // C1 had L4 delivered early already: not among its lessons, so not counted.
        assert_eq!(undated.facets_undated, 1, "E1 placed L4 at the undated line");
        assert_eq!(score(&d, Window { from_ms: 4000, to_ms: i64::MAX }, &identity(&d, None)).unwrap().facets_undated, 0, "only checks in the window");
        // The readout replays only E1 (L4's rewrite): one check.
        let r = replay(&d, &[("L4".to_string(), rewrite(&d, "L4", "zulu yankee whiskey?"))].into(), 0).unwrap();
        assert_eq!(r.stores[0].diagnostics.facets_undated, 1);
        assert!(r.to_string().contains("facets undated 1"), "{r}");
    }

    /// Arm B swaps a rewrite's facets when it gives them and keeps the stored ones when it does not.
    #[test]
    fn arm_b_swaps_facets_only_when_the_rewrite_gives_them() {
        let c = Challenge { id: "L".into(), question: "old?".into(), facets: vec!["stored".into()], ..Challenge::default() };
        let b = |facets: Option<Vec<String>>| {
            let r = Rewrite { question: "new?".into(), consequence: String::new(), base: c.ver(), facets, direction: None };
            swapped(std::slice::from_ref(&c), &[("L".to_string(), r)].into(), |_| true).remove(0)
        };
        assert_eq!((b(None).question, b(None).facets), ("new?".to_string(), vec!["stored".to_string()]));
        assert_eq!(b(Some(vec!["given".into()])).facets, ["given"]);
        assert_eq!(b(Some(Vec::new())).facets, Vec::<String>::new(), "an empty list given clears them");
    }

    /// The reports beside the clauses: B − A per judged channel, per rewrite direction, and the level
    /// probe over the early deliveries; none of them decides, and without a judged channel none is given.
    #[test]
    fn the_readout_reports_per_channel_per_direction_and_the_level_probe() {
        use crate::variants::Direction;
        let u = |channel, class, a, b, direction| Unit { session: 0, lesson: 0, channel, class, ok: true, stale: false, a, b, direction };
        let units = vec![
            u(Channel::Live, Class::Never, true, false, Some(Direction::Narrow)),
            u(Channel::Live, Class::Up, true, true, None),
            u(Channel::Early, Class::Never, true, true, Some(Direction::Narrow)),
            Unit { stale: true, ..u(Channel::Early, Class::Up, true, false, Some(Direction::Broaden)) },
            u(Channel::Stop, Class::Up, true, false, Some(Direction::ReTerm)),
        ];
        let judged = [Channel::Early, Channel::Live];
        let r = readout(&[&units], &judged, 0, 0);
        type Mean = Option<(usize, f64)>;
        let mean = |d: &Option<Diff>| d.as_ref().map(|d| (d.n, d.mean));
        let by: Vec<(Channel, Mean, Mean)> = r.by_channel.as_ref().unwrap().iter().map(|c| (c.channel, mean(&c.diff.never), mean(&c.diff.up))).collect();
        assert_eq!(by, [(Channel::Early, Some((1, 0.0)), None), (Channel::Live, Some((1, -1.0)), Some((1, 0.0)))], "stale and unjudged units left out");
        let dirs: Vec<(Option<Direction>, Mean, Mean)> =
            r.by_direction.as_ref().unwrap().iter().map(|d| (d.direction, mean(&d.diff.never), mean(&d.diff.up))).collect();
        assert_eq!(dirs, [(None, None, Some((1, 0.0))), (Some(Direction::Narrow), Some((2, -0.5)), None)]);
        let level = r.level.as_ref().unwrap();
        assert_eq!((level.never.as_ref().map(|d| (d.n, d.reach_a, d.reach_b)), &level.up), (Some((1, 1.0, 0.0)), &None));
        let none = readout(&[&units], &[], 0, 0);
        assert_eq!((none.by_channel, none.by_direction, none.level), (None, None, None));
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!((v["by_channel"][1]["channel"].as_str(), v["by_channel"][1]["never"]["mean"].as_f64()), (Some("live"), Some(-1.0)), "{v}");
        assert_eq!(v["by_direction"][1]["direction"].as_str(), Some("narrow"));
    }

    /// A variant line's direction and, for a chosen candidate, its facets reach the rewrite; a line of
    /// attempt 1 (no `attempt`, though it records `before`) is no open variant at all.
    #[test]
    fn a_variant_line_gives_its_direction_and_facets() {
        let d = store("direction");
        let base = rewrite(&d, "L1", "x").base;
        let chosen = serde_json::json!({"id": "L1", "base": base, "question": "Before x, has y been considered?", "facets": ["y considered"],
            "direction": "narrow", "chosen": 0, "ms": 1, "before": 4000, "attempt": crate::variants::ATTEMPT});
        let old = serde_json::json!({"id": "L4", "base": rewrite(&d, "L4", "x").base, "question": "Before z, has w been considered?", "ms": 1, "before": 4000});
        std::fs::write(d.join("variants.jsonl"), format!("{chosen}\n{old}\n")).unwrap();
        let (_, rewrites, _) = rewrites_of(&StoreArg { dir: d.to_str().unwrap(), before: None, copied_from: None }).unwrap();
        assert_eq!(
            (rewrites["L1"].direction, rewrites["L1"].facets.clone()),
            (Some(crate::variants::Direction::Narrow), Some(vec!["y considered".to_string()]))
        );
        assert!(!rewrites.contains_key("L4"), "attempt 1's line is not read");
    }

    /// One `up` delivery lost and another gained: `b == a`, yet `lost` is 1, in the readout's lesson
    /// rows and in `score`'s candidates alike.
    #[test]
    fn a_loss_never_hides_behind_a_gain() {
        let both = Reach { n: 2, a: 1, b: 1, lost: 1, gained: 1 };
        let mut t = Tally::default();
        let w = t.lesson("W");
        let u = |a: bool, b: bool| Unit { session: 0, lesson: w, channel: Channel::Live, class: Class::Up, ok: true, stale: false, a, b, direction: None };
        t.units = vec![u(true, false), u(false, true)];
        assert_eq!(lesson_rows(&t, &[Channel::Live])["W"].up, both);
        let mut l = LessonScores { candidates: vec![Score::default()], ..LessonScores::default() };
        let p = |a: bool, b: bool| Probe { lesson: 0, channels: vec![Channel::Live], class: Some(Class::Up), stale: false, a, b: vec![b], no_early: a };
        l.add(&p(true, false));
        l.add(&p(false, true));
        assert_eq!(l.candidates[0].up, both);
        assert_eq!(l.a.up, Reach { n: 2, a: 1, b: 1, lost: 0, gained: 0 }, "A against itself moves nothing");
    }

    /// Every asked lesson comes back with one score per candidate given, in order, delivered or not,
    /// held by the store or not.
    #[test]
    fn score_returns_every_asked_lesson_with_one_score_per_candidate() {
        let d = store("every");
        let map = probed(
            &d,
            vec![
                ("L4", vec![cand("zulu?", &[]), cand("orion widget cache?", &[])]),
                ("L9", vec![cand("a?", &[]), cand("b?", &[]), cand("c?", &[])]),
                ("L2", vec![]),
            ],
        );
        let s = score(&d, ALL, &map).unwrap();
        let lens: Vec<(&str, usize)> = s.lessons.iter().map(|(id, l)| (id.as_str(), l.candidates.len())).collect();
        assert_eq!(lens, [("L2", 0), ("L4", 2), ("L9", 3)]);
        let l4 = &s.lessons["L4"];
        assert_eq!((l4.candidates[0].never.b, l4.candidates[1].never.b), (0, 1), "in the order given");
        assert_eq!(s.lessons["L9"].base, "", "not in the store: no base, nothing scored");
    }

    /// Attempt 2 on a real store copy (`BORG_WORDING_STORE`): the lessons the flag rule marks at T (now,
    /// or `BORG_WORDING_NOW` ms) scored with identity candidates over `[T − 28 d, T)`. Prints the judged
    /// channels and how many flagged lessons have an `up` delivery there; every candidate must score as A.
    #[test]
    #[ignore = "reads a real store copy named by BORG_WORDING_STORE"]
    fn real_store_score_identity() {
        let Some(home) = std::env::var_os("BORG_WORDING_STORE").map(PathBuf::from) else { return };
        let now = std::env::var("BORG_WORDING_NOW").ok().and_then(|v| v.parse().ok()).unwrap_or_else(crate::learn::now_ms);
        let hours: i64 = std::env::var("BORG_WORDING_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(28 * 24);
        let window = Window { from_ms: now - hours * 3600 * 1000, to_ms: now };
        let log = crate::variants::log_in(&home);
        let evidence = crate::variants::verdicts(&log, Some(now), 0);
        let flagged: HashSet<&str> = crate::variants::flagged(&evidence).into_iter().map(|f| f.id).collect();
        let mut map = identity(&home, Some(now));
        map.retain(|id, _| flagged.contains(id.as_str()));
        let s = score(&home, window, &map).unwrap();
        let up = s.lessons.values().filter(|l| l.a.up.n > 0).count();
        let up_reached = s.lessons.values().filter(|l| l.a.up.a > 0).count();
        println!("channels {:?}\njudged {:?}\nunreproducible {:?}", s.channels, s.judged, s.unreproducible);
        println!(
            "flagged {}, scored {}, with an up delivery on a judged channel {up} (A reaches one: {up_reached}), no_evidence {}",
            flagged.len(),
            s.lessons.len(),
            s.lessons.len() - up
        );
        let moved: Vec<&String> = s.lessons.iter().filter(|(_, l)| l.candidates.iter().any(|c| *c != l.a)).map(|(id, _)| id).collect();
        println!("identity candidates scoring other than A: {moved:?}");
        if let Some(out) = std::env::var_os("BORG_WORDING_OUT") {
            std::fs::write(out, serde_json::to_string_pretty(&s).unwrap()).unwrap();
        }
        assert!(moved.is_empty(), "{moved:?}");
    }
}
