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
//!
//! **Ranking arms** (`score_ranking`, Slice I1 of reports/importance.md, "Slice I1 pre-registration";
//! `borg debug wording --ranking`): the same labelled deliveries `score` counts, each check ranked under
//! other weights at a budget scale s. The wording never changes, so each check is placed, derived and
//! indexed once as `score` does it (`PoolIndex`, `EarlyIndex`); an arm only swaps each lesson's weight and
//! exploration factor in (`Ranking`): Today (the replay as it is: a pool check's eligible lessons at the
//! row's logged weight), TodayDerived (the weight derived at the check everywhere, a fidelity check),
//! Value (memory.rs `Memory::value_weight`: the value posterior without the frequency factor) and
//! ValueConsequence (Value × a lesson's consequence, 1 when unknown). Trust stays the row's at a pool
//! check in every arm. At scale s a pool check fills ⌊budget · s⌋ tokens and early takes at most
//! `EARLY_CAP` above s = 0.5, `EARLY_CAP / 2` at or below it; s = 1 is today's replay exactly. Per check
//! and (arm, scale): O(L) to swap the weights, one ranking and fill O(L log L); in all O(C · (L + R +
//! context) + C · A · S · L log L) for A arms and S scales, and O(R + L log L) once for the value drivers.
//!
//! **The learned arm** (Slice I2, "Slice I2 pre-registration"; `--model`): Learned keeps Today's
//! weights, draws and relevance gates (scope, dormant recall, the early `RELATIVE` bar, the eligible
//! set, the prefilter gate) and orders the lessons its check ranked by the model's key P × E / tokens
//! in place of their score (`RankKey`, `rekey`): at a pool check the shortlist's head and the fill
//! follow the key; early, the plain lessons over the bar enter the session's draw (`explored`) at their
//! key, standing lessons still first. A key equal to the score is Today exactly. The key reads
//! `features`, the one place a ranked lesson's features are computed; `--features` dumps the same
//! features for every labelled delivery before the window's end (`score_features`), the fit's rows
//! those before its start. O(1) per ranked lesson on top of the ranking.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conscience::{self, Challenge};
use crate::glmm::sigmoid;
use crate::jsonl::Text;
use crate::memory::Memory;
use crate::outcome::{self, Outcome};
use crate::rank::{self, CheckAt, RankKey, rekey};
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
    let sc = each_check(
        home,
        window,
        |_| Scoring::new(asked),
        |world, rows, files, ds, sc| match files {
            Some(f) => score_check(world, rows, f, ds, sc),
            None => ds.iter().for_each(|d| sc.fid.miss(d, Unreproducible::NoState)),
        },
    )?;
    Ok(sc.finish())
}

/// Every labelled delivery of the store `home` in `window` (every lesson's), check by check, one
/// session's files at a time: `init` makes the pass's state from the store's world, `check` replays one
/// check's deliveries (`files` None: the session's state file is gone). `score` and `score_ranking`
/// share it. O(R + P + L) to read and index, then `check` per check.
///
/// # Errors
/// As `replay`.
fn each_check<T>(
    home: &Path,
    window: Window,
    init: impl FnOnce(&World) -> T,
    mut check: impl FnMut(&World, &HashMap<&str, PoolRow>, Option<&SessionFiles>, &[&Delivery], &mut T),
) -> Result<T, ReplayError> {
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
    let mut acc = init(&world);
    let state = home.join("state");
    // One session's files at a time.
    for (session, checks) in by_session(&found) {
        let files = SessionFiles::read(&state, session)?;
        for ds in checks.values() {
            check(&world, &rows, files.as_ref(), ds, &mut acc);
        }
    }
    Ok(acc)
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
    #[error("budget scale {0} is not in (0, 1]")]
    Scale(f64),
    #[error("ranking passes over other arms or scales cannot be pooled")]
    ArmsDiffer,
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
    /// Its final label (`finals`), of which `class` is the fold: the feature dump's (`FeatureRow`).
    label: Label,
    ms: i64,
    ver: Option<&'a str>,
    rel: Option<f64>,
}

fn class_of(label: Label) -> Option<Class> {
    match label {
        Label::Changed | Label::Ignored | Label::Remains => Some(Class::Up),
        Label::NotArisen => Some(Class::Never),
        Label::Open | Label::Unclear | Label::Censored => None,
    }
}

type Key<'a> = (&'a str, &'a str, &'a str);

/// Each (session, check, lesson)'s final label: its verdicts in log order, folded by select/summary.rs
/// `fold_final` (placebos and records without a check join nothing). O(R).
fn finals(local: &[Outcome]) -> HashMap<Key<'_>, Label> {
    let mut out: HashMap<Key, Label> = HashMap::new();
    for o in local {
        crate::select::summary::fold_final(
            &mut out,
            &o.kind,
            &o.channel,
            &o.check,
            o.lessons.iter().map(|l| (o.session.as_str(), o.check.as_str(), l.as_str())),
        );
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
            let Some(label) = finals.get(&key).copied() else { continue };
            let Some(class) = class_of(label) else { continue };
            let ver = o.ver.get(i).map(String::as_str).filter(|v| !v.is_empty());
            out.push(Delivery { session: key.0, check: key.1, lesson: key.2, channel, class, label, ms: o.ms, ver, rel: o.rel.get(i).copied() });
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
        let (all, undated, _) = self.at_memory(session, place, t);
        (all, undated)
    }

    /// `at`, and each given lesson's memory as of `t` (memory.rs `derive`, what `weigh` set its weight
    /// from): the ranking arms re-weigh from it (`Ranking`). O(L + R).
    fn at_memory(&self, session: &str, place: &str, t: i64) -> (Vec<Challenge>, HashSet<String>, HashMap<String, Memory>) {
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
        let memory = self.weigh(&mut all, session, t);
        (all, undated, memory)
    }

    /// Each lesson's memory as of `t` for `session` (conscience.rs `load_as`), its trust as now; the
    /// memory it weighed them from.
    fn weigh(&self, all: &mut [Challenge], session: &str, t: i64) -> HashMap<String, Memory> {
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
        memory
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
    early_delivered_capped(cs, ranked, topics, done, conscience::EARLY_CAP)
}

/// `early_delivered_from` with at most `cap` lessons in place of `EARLY_CAP` (the ranking arms' budget
/// pressure, `early_cap`).
fn early_delivered_capped(cs: &[Challenge], ranked: &[(f64, &Challenge)], topics: &[String], done: &HashSet<&str>, cap: usize) -> HashSet<String> {
    early_delivered_keyed(cs, ranked, topics, done, cap, None)
}

/// `early_delivered_capped` with each plain lesson that cleared the relevance bar ordered by `key` in
/// place of its score (`RankKey`, at its line cost, whole.rs `cost`): the bar, the standing lessons
/// (ahead of every key), the session's draw over the order (`explored`), the cap and the characters are
/// today's. None is `early_delivered_capped` exactly. O(L log L).
fn early_delivered_keyed(
    cs: &[Challenge],
    ranked: &[(f64, &Challenge)],
    topics: &[String],
    done: &HashSet<&str>,
    cap: usize,
    key: Option<&dyn RankKey>,
) -> HashSet<String> {
    let mut pool = conscience::standing_pool(cs, topics, done);
    let plain = conscience::early_pool_from(ranked, topics, done);
    match key {
        None => pool.extend(plain),
        Some(k) => {
            let at = CheckAt { early: true, top: early_top(ranked, topics).unwrap_or(0.0), vector: &[], q: None };
            pool.extend(plain.into_iter().map(|(s, c)| (k.key(at, s, c, crate::whole::cost(c)), c)));
        }
    }
    let selected: Vec<&Challenge> = conscience::explored(pool.iter().copied()).into_iter().take(cap).collect();
    let n = conscience::render_early(&selected, topics).map_or(0, |(_, n)| n);
    selected.iter().take(n).map(|c| c.id.clone()).collect()
}

/// The best on-topic score of an early check (`early_pool_from`'s bar is `RELATIVE` × it), from the
/// ranking of the lessons over the context's work text (`ranked`, `conscience::rank`); None without an
/// on-topic match.
fn early_top(ranked: &[(f64, &Challenge)], topics: &[String]) -> Option<f64> {
    conscience::early_pool_from(ranked, topics, &HashSet::new()).first().map(|&(top, _)| top)
}

/// A delivered lesson's score over the best on-topic match (hook.rs `rel_in`), rounded as logged,
/// from the ranking of the lessons over the context's work text (`ranked`, `conscience::rank`).
fn early_rel(ranked: &[(f64, &Challenge)], topics: &[String], id: &str) -> Option<f64> {
    let top = early_top(ranked, topics)?;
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
    pool_shown_keyed(cs, p, ix, None)
}

/// `pool_shown_in` with the ranked lessons ordered by `key` in place of their score (`rekey`): the
/// gate, scope, dormant recall and the eligible set are today's; the shortlist's head and the fill
/// follow the key. None is `pool_shown_in` exactly.
fn pool_shown_keyed(cs: &[Challenge], p: &PoolInput, ix: &PoolIndex, key: Option<&dyn RankKey>) -> Option<HashSet<String>> {
    if crate::prefilter::skip_in(cs, ix.turn.scores(0.0), &ix.turn_names, &ix.successors).is_some() {
        return None;
    }
    let ranked = conscience::rank_raw_in(cs, ix.work.scores(0.0), &ix.scope_names, &ix.successors);
    let ranked = match key {
        None => ranked,
        Some(k) => {
            let at = pool_at(&ranked, p);
            rekey(ranked, k, at, |c| ix.cost(cs, c))
        }
    };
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
    pool_input_with(world, row, f, session, check, |t| world.at(session, &f.place, t))
}

/// `pool_input` with the lessons as of the check's moment `t` from `load` (`World::at`, or
/// `World::at_memory` keeping the memory beside).
fn pool_input_with<'r>(
    world: &World,
    row: &'r PoolRow,
    f: &SessionFiles,
    session: &str,
    check: &str,
    load: impl FnOnce(i64) -> (Vec<Challenge>, HashSet<String>),
) -> Result<PoolInput<'r>, Unreproducible> {
    let at = line_at(&f.ctx, &format!("#borg-checking @{check}")).ok_or(Unreproducible::NoMarker)?;
    let state = f.ctx.get(..at).unwrap_or_default();
    let message = crate::hook::proposal_of(&f.edits, check).unwrap_or_default();
    let t = world.stops.get(check).copied().unwrap_or(row.ms);
    let at: HashMap<&str, usize> = row.ids.iter().enumerate().map(|(i, id)| (&**id, i)).collect();
    let (cs, undated) = pool_lessons(world, row, &at, load(t), state, t);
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

// ---- Slice I1: ranking arms under budget pressure (reports/importance.md) ----

/// Pre-registered (Slice I1): the ranking replay's window, the days before a store copy's cutoff.
pub const RANKING_DAYS: i64 = 28;

/// One ranking arm of Slice I1 (reports/importance.md, "Slice I1 pre-registration"): the weight and
/// exploration factor each lesson ranks with at a replayed check. Relevance (BM25 and the logged vector
/// hits), trust, seeds, budgets, dormancy and the window are the same in every arm.
#[derive(Debug, Clone, PartialEq)]
pub enum Ranking {
    /// Arm A: the replay as it is. A pool check ranks the eligible lessons at the weight and trust its
    /// pool row logged; an early check at the weight derived at the check (memory.rs `Memory::weight`).
    Today,
    /// Arm A′ (fidelity): the weight derived at the check even at a pool check; trust still the row's.
    TodayDerived,
    /// Arm B1: frequency removed, `Memory::value_weight` without a session as the weight, the session's
    /// value draw over it as the exploration factor (the shape `World::weigh` gives arm A); trust the
    /// row's at a pool check.
    Value,
    /// Arm B2: B1's weight times the lesson's consequence `c` (memory.rs `read_consequence`, a map fit
    /// only on the checks before the window; 1 for a lesson the map does not hold).
    ValueConsequence(HashMap<String, f64>),
    /// Arm L (Slice I2): today's weights, draws and relevance gates, the ranked lessons ordered by the
    /// model's key P × E / tokens in place of their score (`LearnedModel`, `read_model`; `RankKey`).
    Learned(Box<LearnedModel>),
}

impl Ranking {
    /// The arm's name in the JSON (`RankingScore::arms`, `ArmTotals::arm`).
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Ranking::Today => "today",
            Ranking::TodayDerived => "today_derived",
            Ranking::Value => "value",
            Ranking::ValueConsequence(_) => "value_consequence",
            Ranking::Learned(_) => LEARNED,
        }
    }

    /// The key the arm orders the ranked lessons by in place of their score: Learned's model; None for
    /// every other arm (the score). O(1).
    fn key(&self) -> Option<&dyn RankKey> {
        match self {
            Ranking::Learned(m) => Some(m.as_ref()),
            Ranking::Today | Ranking::TodayDerived | Ranking::Value | Ranking::ValueConsequence(_) => None,
        }
    }

    /// The (weight, explore) lesson `c` ranks with under this arm: `today` what arm A ranks it with at
    /// the check, `m` its memory as of the check (without one, arm A's). O(1).
    fn weights(&self, c: &Challenge, today: (f64, f64), m: Option<&Memory>, session: &str) -> (f64, f64) {
        let Some(m) = m else { return today };
        let value = || {
            let w = m.value_weight(&c.id, None);
            (w, if w > 0.0 { m.value_weight(&c.id, Some(session)) / w } else { 1.0 })
        };
        match self {
            Ranking::Today | Ranking::Learned(_) => today,
            Ranking::TodayDerived => (m.weight(&c.id, None), today.1),
            Ranking::Value => value(),
            Ranking::ValueConsequence(map) => {
                let (w, e) = value();
                (w * map.get(&c.id).copied().unwrap_or(1.0), e)
            }
        }
    }
}

// ---- Slice I2: the learned key ----

/// Arm L's name (`Ranking::name`).
pub const LEARNED: &str = "learned";

/// A pool check's `CheckAt`, from its ranking `ranked` (`conscience::rank_raw_in`, best first): the best
/// ranked score and the vector hits its pool row flagged. O(1).
fn pool_at<'v>(ranked: &[(f64, &Challenge)], p: &'v PoolInput) -> CheckAt<'v> {
    CheckAt { early: false, top: ranked.first().map_or(0.0, |&(s, _)| s), vector: &p.vector, q: None }
}

/// Slice I2's features of a ranked lesson at a check (reports/importance.md, "Slice I2
/// pre-registration"), in the order and under the names the model file's `coef` gives them
/// (`read_model`). The learned key (`LearnedModel`) and the feature dump (`FeatureRow`) both read
/// them from `features`, so the fit sees what the arm computes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Features {
    /// ln of the lesson's relevance: its BM25 match after scope, dormant recall and successors, before
    /// weight and trust (the score × `trust::NEUTRAL` / (weight × trust)).
    pub ln_bm25: f64,
    /// Its score over the check's best (`CheckAt::top`), in (0, 1].
    pub relative: f64,
    /// 1 when the pool row flagged it a vector hit, else 0 (always 0 early).
    pub vector: f64,
    /// Its activation (memory.rs `Memory::activation`) derived at the check.
    pub activation: f64,
    /// Its usefulness belief's mean at the check (memory.rs `Memory::mean`, `Challenge::belief`).
    pub belief: f64,
    /// 1 at an early check, 0 at a pool check: a pool check ranks before its model grades, so whether a
    /// lesson goes live or queued is not known when it is ranked.
    pub early: f64,
    /// ln of its line's tokens (whole.rs `cost`, the budget's unit).
    pub ln_tokens: f64,
    /// Its trust at the check (a pool check's logged trust; trust.rs, `NEUTRAL` without evidence).
    pub trust: f64,
}

impl Features {
    /// Σ wₖ·xₖ over the features. O(1).
    fn dot(&self, w: &Features) -> f64 {
        self.ln_bm25 * w.ln_bm25
            + self.relative * w.relative
            + self.vector * w.vector
            + self.activation * w.activation
            + self.belief * w.belief
            + self.early * w.early
            + self.ln_tokens * w.ln_tokens
            + self.trust * w.trust
    }

    /// Every feature, in field order (the model file's check). O(1).
    fn values(&self) -> [f64; 8] {
        [self.ln_bm25, self.relative, self.vector, self.activation, self.belief, self.early, self.ln_tokens, self.trust]
    }
}

/// The features of lesson `c`, ranked at `score` (relevance × weight × trust / `trust::NEUTRAL`,
/// `conscience::rank_raw_in`; above 0) at the check `at`, its line costing `tokens`: the shared ones
/// from rank.rs `raw_features`, the one place they are computed (`Features`), with I2's own belief,
/// early flag and linear trust beside them. Read at the weights the check ranked with (arm A's: a pool
/// check's logged weight and trust). O(1) plus the vector hits.
fn features(at: CheckAt, score: f64, c: &Challenge, tokens: usize) -> Features {
    let x = rank::raw_features(&rank::Member::of(&at, score, c, tokens), at.top);
    let (a, b) = c.belief;
    Features {
        ln_bm25: x[rank::LN_BM25],
        relative: x[rank::RELATIVE],
        vector: x[rank::VECTOR],
        activation: x[rank::ACT],
        belief: a / (a + b),
        early: f64::from(u8::from(at.early)),
        ln_tokens: x[rank::LN_TOKENS],
        trust: c.trust,
    }
}

/// Slice I2's learned model of one store (`read_model`): P = σ(intercept + coef · features + the
/// lesson's effect), the chance a delivery changes the work; E, the lesson's expected impact when it
/// does (its `impact`, else `store_mean`). Its key is P × E / tokens: filling a budget by value per
/// token (the knapsack's greedy rule).
#[derive(Debug, Clone, PartialEq)]
pub struct LearnedModel {
    intercept: f64,
    coef: Features,
    lesson_effect: HashMap<String, f64>,
    impact: HashMap<String, f64>,
    store_mean: f64,
}

impl LearnedModel {
    /// P(changed | delivered) of lesson `id` with features `f`; a lesson without an effect at 0. O(1).
    #[must_use]
    pub fn p(&self, id: &str, f: &Features) -> f64 {
        sigmoid(self.intercept + self.coef.dot(f) + self.lesson_effect.get(id).copied().unwrap_or(0.0))
    }

    /// E[impact | changed] of lesson `id`: its impact, else the store's mean. O(1).
    #[must_use]
    pub fn e(&self, id: &str) -> f64 {
        self.impact.get(id).copied().unwrap_or(self.store_mean)
    }
}

impl RankKey for LearnedModel {
    fn key(&self, at: CheckAt, score: f64, c: &Challenge, tokens: usize) -> f64 {
        self.p(&c.id, &features(at, score, c, tokens)) * self.e(&c.id) / tokens.max(1) as f64
    }
}

/// Why a learned model file (`read_model`) cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// The file cannot be read.
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file is no model object (a missing or unknown feature in `coef` included).
    #[error("{}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// A number the key reads is not finite, or an impact or the store mean is not above 0.
    #[error("{}: {what} is not a finite number{}", path.display(), if *positive { " above 0" } else { "" })]
    Invalid { path: PathBuf, what: String, positive: bool },
    /// The model was fit before another instant than the replay window's start: fit later, it read the
    /// outcomes of deliveries inside the window L is judged on; fit earlier, it belongs to another window.
    #[error(
        "{}: fit on the deliveries before {fit_before_ms}, but the replay window starts at {from_ms}: pass the --before the model was fit for, or refit it",
        path.display()
    )]
    Window { path: PathBuf, fit_before_ms: i64, from_ms: i64 },
}

/// The learned model file (`read_model`). Other top-level fields (the fit's report) are skipped
/// unread. Keys are owned: the maps outlive the file's text (they ride in the ranking arm).
#[derive(Deserialize)]
struct ModelFile {
    fit_before_ms: i64,
    intercept: f64,
    coef: Features,
    lesson_effect: HashMap<String, f64>,
    impact: HashMap<String, f64>,
    store_mean: f64,
}

/// Reads Slice I2's learned model (arm L) for the replay window starting at `from_ms`: a JSON object
/// `{"fit_before_ms": ms, "intercept": b0, "coef": {feature: b}, "lesson_effect": {lesson_id: u},
/// "impact": {lesson_id: E}, "store_mean": E0, ...}` written by eval/importance/importance.py
/// `rank-fit`, `coef` naming every feature of `Features` and no other. The fit must stop exactly at the
/// window's start, as `memory::read_consequence`'s, so L never reads the outcomes of the deliveries it
/// is judged on. O(n) in the file's size.
///
/// # Errors
///
/// `Io` when the file cannot be read, `Parse` when it is no such object, `Window` when `fit_before_ms`
/// is not `from_ms`, `Invalid` for a number that is not finite (an impact or the store mean also when
/// not above 0).
pub fn read_model(path: &Path, from_ms: i64) -> Result<LearnedModel, ModelError> {
    let text = std::fs::read_to_string(path).map_err(|source| ModelError::Io { path: path.to_path_buf(), source })?;
    let file: ModelFile = serde_json::from_str(&text).map_err(|source| ModelError::Parse { path: path.to_path_buf(), source })?;
    if file.fit_before_ms != from_ms {
        return Err(ModelError::Window { path: path.to_path_buf(), fit_before_ms: file.fit_before_ms, from_ms });
    }
    let invalid = |what: String, positive: bool| ModelError::Invalid { path: path.to_path_buf(), what, positive };
    if !file.intercept.is_finite() {
        return Err(invalid("intercept".into(), false));
    }
    if !file.coef.values().iter().all(|w| w.is_finite()) {
        return Err(invalid("a coefficient".into(), false));
    }
    if let Some(id) = file.lesson_effect.iter().find(|(_, u)| !u.is_finite()).map(|(id, _)| id) {
        return Err(invalid(format!("the effect of lesson {id}"), false));
    }
    if let Some(id) = file.impact.iter().find(|(_, e)| !(e.is_finite() && **e > 0.0)).map(|(id, _)| id) {
        return Err(invalid(format!("the impact of lesson {id}"), true));
    }
    if !(file.store_mean.is_finite() && file.store_mean > 0.0) {
        return Err(invalid("store_mean".into(), true));
    }
    Ok(LearnedModel { intercept: file.intercept, coef: file.coef, lesson_effect: file.lesson_effect, impact: file.impact, store_mean: file.store_mean })
}

/// The pool budget at scale `s`: ⌊budget · s⌋ tokens (s = 1 keeps it).
fn scaled(budget: usize, s: f64) -> usize {
    (budget as f64 * s).floor() as usize
}

/// The early cap at scale `s`: `EARLY_CAP` (as logged) above one half, `EARLY_CAP / 2` at or below it.
fn early_cap(s: f64) -> usize {
    if s > 0.5 { conscience::EARLY_CAP } else { conscience::EARLY_CAP / 2 }
}

/// One labelled delivery under every (arm, scale) of a `score_ranking` pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RankingRow {
    pub store: String,
    pub session: String,
    pub check: String,
    pub lesson: String,
    pub channel: Channel,
    pub class: Class,
    /// A value driver (the pre-registration): ≥ 1 changed result before the window start, and its value
    /// posterior's mean then ≥ the store's median over the lessons with a judged result before it.
    pub value_driver: bool,
    /// The replay could run the delivery's check; an unreproducible one reaches nothing in any arm.
    pub ok: bool,
    /// Per (arm, scale), at `arm_idx * scales.len() + scale_idx`: whether that ranking shows the lesson.
    pub reached: Vec<bool>,
}

/// One labelled delivery of Slice I2's feature dump (`score_features`, `--features`): its keys, its
/// channel and final label (`finals`: the fit's label), its asked record's moment, the window start the
/// dump was made for (the rows before it are the fit's), whether the replay ran its check, and where
/// its check ranked its lesson, the score (arm A's order), the line's tokens and the features (None
/// where it did not rank it: the learned key never orders such a lesson either).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureRow {
    pub store: String,
    pub session: String,
    pub check: String,
    pub lesson: String,
    pub channel: Channel,
    pub label: Label,
    pub ms: i64,
    pub window_from_ms: i64,
    pub ok: bool,
    pub score: Option<f64>,
    pub tokens: Option<usize>,
    pub features: Option<Features>,
}

impl FeatureRow {
    /// Delivery `d` of store `store`, with its check's ranking of it (`ranked_features`). The window
    /// start is set by `score_features`.
    fn of(store: &str, d: &Delivery, ok: bool, at: Option<(f64, usize, Features)>) -> FeatureRow {
        FeatureRow {
            store: store.to_string(),
            session: d.session.to_string(),
            check: d.check.to_string(),
            lesson: d.lesson.to_string(),
            channel: d.channel,
            label: d.label,
            ms: d.ms,
            window_from_ms: 0,
            ok,
            score: at.map(|a| a.0),
            tokens: at.map(|a| a.1),
            features: at.map(|a| a.2),
        }
    }
}

/// One (arm, scale)'s cost over the replayed checks, against arm `today` at the same scale: the tokens
/// (whole.rs `cost`) of the lessons it shows, those it shows that Today does not (added) and the reverse
/// (dropped), and at pool checks the prefilter gate's openings and those it opens or closes against
/// Today.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ArmTotals {
    pub arm: String,
    pub scale: f64,
    pub checks: usize,
    pub tokens_shown: usize,
    pub tokens_added: usize,
    pub tokens_dropped: usize,
    pub gate_opens: usize,
    pub gate_opens_added: usize,
    pub gate_opens_lost: usize,
}

/// A `score_ranking` pass (or several stores' pooled, `pooled`): the arms and scales in their order,
/// each channel's fidelity of arm Today at scale 1 (the identity, as `score` counts it) and the channels
/// it judges, the deliveries it could not replay, each (arm, scale)'s totals and every delivery's row.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RankingScore {
    pub arms: Vec<String>,
    pub scales: Vec<f64>,
    pub channels: Vec<ChannelRow>,
    pub judged: Vec<Channel>,
    /// Reached by the identity over every labelled delivery; None without one.
    pub fidelity: Option<f64>,
    pub unreproducible: BTreeMap<Unreproducible, usize>,
    /// Per (arm, scale), indexed as `RankingRow::reached`.
    pub totals: Vec<ArmTotals>,
    pub rows: Vec<RankingRow>,
}

impl RankingScore {
    /// `self` and `other` (another store's pass over the same arms and scales) pooled: the rows one
    /// after the other, the counts summed, the fidelity and judged channels over both. O(rows).
    ///
    /// # Errors
    /// `ArmsDiffer` when the two passes ran other arms or scales.
    pub fn pooled(mut self, other: RankingScore) -> Result<RankingScore, ReplayError> {
        if self.arms != other.arms || self.scales.len() != other.scales.len() || self.scales.iter().zip(&other.scales).any(|(a, b)| a.to_bits() != b.to_bits())
        {
            return Err(ReplayError::ArmsDiffer);
        }
        let mut by: BTreeMap<Channel, (usize, usize, usize)> = BTreeMap::new();
        for c in self.channels.iter().chain(&other.channels) {
            let e = by.entry(c.channel).or_default();
            (e.0, e.1, e.2) = (e.0 + c.labelled, e.1 + c.reproducible, e.2 + c.reached_a);
        }
        self.channels = by
            .into_iter()
            .map(|(channel, (labelled, reproducible, reached_a))| ChannelRow {
                channel,
                labelled,
                reproducible,
                reached_a,
                fidelity: share(reached_a, labelled),
            })
            .collect();
        self.judged = judged_of(&self.channels);
        let (reached, labelled) = self.channels.iter().fold((0, 0), |(r, l), c| (r + c.reached_a, l + c.labelled));
        self.fidelity = (labelled > 0).then(|| share(reached, labelled));
        for (why, n) in other.unreproducible {
            *self.unreproducible.entry(why).or_default() += n;
        }
        for (t, o) in self.totals.iter_mut().zip(other.totals) {
            t.checks += o.checks;
            (t.tokens_shown, t.tokens_added, t.tokens_dropped) =
                (t.tokens_shown + o.tokens_shown, t.tokens_added + o.tokens_added, t.tokens_dropped + o.tokens_dropped);
            (t.gate_opens, t.gate_opens_added, t.gate_opens_lost) =
                (t.gate_opens + o.gate_opens, t.gate_opens_added + o.gate_opens_added, t.gate_opens_lost + o.gate_opens_lost);
        }
        self.rows.extend(other.rows);
        Ok(self)
    }

    /// Slice I1's pre-registered readout of arm `b` against arm `a` (arm names, `Ranking::name`): at
    /// every scale, B − A on the "came up" and the "never" deliveries and on the value drivers' "came
    /// up" ones; then the three clauses and the verdict (`RankingReadout`). The units are `diff`'s: a
    /// delivery counts when the replay ran it (`RankingRow::ok`) and its channel is `judged`; an
    /// unreproducible one is in no denominator. Each store is one stratum of the session bootstrap
    /// (`bootstrap`: `RESAMPLES`, `SEED`). NOT RUN without labelled deliveries, without a judged
    /// channel, when the pass lacks either arm or the scale a clause reads, or when a clause has no
    /// delivery to count.
    ///
    /// Cost: O(S · (rows + RESAMPLES · sessions)) over the S scales, each scale's three differences one
    /// pass over the rows to build the units and one bootstrap.
    #[must_use]
    pub fn decide(&self, b: &str, a: &str) -> RankingReadout {
        let (bi, ai) = (self.arms.iter().position(|x| x == b), self.arms.iter().position(|x| x == a));
        let levels: Vec<RankingLevel> = match (bi, ai) {
            (Some(bi), Some(ai)) => (0..self.scales.len()).map(|k| self.level(bi, ai, k)).collect(),
            _ => Vec::new(),
        };
        let at = |s: f64| levels.iter().find(|l| l.scale.to_bits() == s.to_bits());
        let (pressure, logged) = (at(PRESSURE), at(1.0));
        let primary = pressure.and_then(|l| l.drivers_up.clone());
        let non_inferior = pressure.and_then(|l| l.up.clone());
        let harm = logged.and_then(|l| l.up.clone());
        let missing = match (bi, ai, pressure, logged) {
            _ if self.fidelity.is_none() => Some("no labelled deliveries".to_string()),
            _ if self.judged.is_empty() => Some(format!("no channel's fidelity reaches {FIDELITY:.2}: the replay does not reproduce the decisions")),
            (None, ..) => Some(format!("arm {b} not in the pass")),
            (_, None, ..) => Some(format!("arm {a} not in the pass")),
            (_, _, None, _) => Some(format!("scale {PRESSURE} not replayed")),
            (_, _, _, None) => Some("scale 1 not replayed".to_string()),
            _ => None,
        };
        let (verdict, why) = match (missing, &primary, &non_inferior, &harm) {
            (Some(why), ..) => (Verdict::NotRun, why),
            (None, Some(p), Some(n), Some(h)) => {
                let met = |ok: bool| if ok { "met" } else { "not met" };
                let (p_ok, n_ok, h_ok) = (p.lo > 0.0, n.lo >= NON_INFERIOR, h.lo >= HARM);
                let why = format!(
                    "primary (value drivers' came up at s={PRESSURE}: lo {:+.3} > 0) {}, non-inferiority (came up at s={PRESSURE}: lo {:+.3} >= {NON_INFERIOR:+.2}) {}, harm (came up at s=1: lo {:+.3} >= {HARM:+.2}) {}",
                    p.lo,
                    met(p_ok),
                    n.lo,
                    met(n_ok),
                    h.lo,
                    met(h_ok)
                );
                (if p_ok && n_ok && h_ok { Verdict::Pass } else { Verdict::Fail }, why)
            }
            (None, None, ..) => (Verdict::NotRun, format!("no reproducible came-up delivery of a value driver at s={PRESSURE} on a judged channel")),
            (None, ..) => (Verdict::NotRun, "no reproducible came-up delivery on a judged channel".to_string()),
        };
        RankingReadout { b: b.to_string(), a: a.to_string(), verdict, why, primary, non_inferior, harm, levels }
    }

    /// B − A at scale index `k`, arm `b` against arm `a` (indexes into `arms`). O(rows + RESAMPLES ·
    /// sessions).
    fn level(&self, b: usize, a: usize, k: usize) -> RankingLevel {
        let all = self.strata(b, a, k, |_| true);
        let drivers = self.strata(b, a, k, |r| r.value_driver);
        let (all, drivers): (Vec<&[Unit]>, Vec<&[Unit]>) = (all.iter().map(Vec::as_slice).collect(), drivers.iter().map(Vec::as_slice).collect());
        RankingLevel {
            scale: self.scales.get(k).copied().unwrap_or(f64::NAN),
            up: diff(&all, Class::Up, &self.judged),
            never: diff(&all, Class::Never, &self.judged),
            drivers_up: diff(&drivers, Class::Up, &self.judged),
        }
    }

    /// The rows `keep` takes as `diff`'s units at scale index `k` (A's reach arm `a`'s, B's arm `b`'s),
    /// one stratum per store in store order, sessions numbered within their store. No ranking row is
    /// stale (no wording changes) and none has a lesson index or direction (`diff` reads neither). O(rows).
    fn strata(&self, b: usize, a: usize, k: usize, keep: impl Fn(&RankingRow) -> bool) -> Vec<Vec<Unit>> {
        let n = self.scales.len();
        let mut by: BTreeMap<&str, (HashMap<&str, usize>, Vec<Unit>)> = BTreeMap::new();
        for r in self.rows.iter().filter(|r| keep(r)) {
            let (sessions, units) = by.entry(r.store.as_str()).or_default();
            let next = sessions.len();
            let session = *sessions.entry(r.session.as_str()).or_insert(next);
            let reached = |arm: usize| r.reached.get(arm * n + k).copied().unwrap_or(false);
            units.push(Unit { session, lesson: 0, channel: r.channel, class: r.class, ok: r.ok, stale: false, a: reached(a), b: reached(b), direction: None });
        }
        by.into_values().map(|(_, units)| units).collect()
    }
}

/// Pre-registered (Slice I1): the budget scale the primary and non-inferiority clauses read.
pub const PRESSURE: f64 = 0.5;
/// Pre-registered (Slice I1): the lowest lower bound of all "came up" B − A at `PRESSURE` that passes.
pub const NON_INFERIOR: f64 = -0.02;

/// B − A at one budget scale (`RankingScore::decide`): every judged "came up" and "never" delivery,
/// and the value drivers' "came up" ones; None without any.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankingLevel {
    pub scale: f64,
    pub up: Option<Diff>,
    pub never: Option<Diff>,
    pub drivers_up: Option<Diff>,
}

/// Slice I1's pre-registered decision of arm `b` against arm `a` (`RankingScore::decide`). PASS needs
/// all three: the primary (the value drivers' "came up" at s = `PRESSURE`, lower bound > 0), the
/// non-inferiority (all "came up" at s = `PRESSURE`, lower bound ≥ `NON_INFERIOR`) and the harm bar
/// (all "came up" at s = 1, lower bound ≥ `HARM`). `levels` reports every scale, "never" included.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankingReadout {
    pub b: String,
    pub a: String,
    pub verdict: Verdict,
    pub why: String,
    pub primary: Option<Diff>,
    pub non_inferior: Option<Diff>,
    pub harm: Option<Diff>,
    pub levels: Vec<RankingLevel>,
}

impl RankingReadout {
    /// Each scale's differences, without the verdict: for a pair the bars do not decide (A′ against A,
    /// whose B1 bars would read perfect fidelity as FAIL). O(scales).
    fn write_levels(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} - {} (reported, no verdict)", self.b, self.a)?;
        self.levels_only(f)
    }

    fn levels_only(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for l in &self.levels {
            write_diff(f, &format!("s={} came up", l.scale), l.up.as_ref())?;
            write_diff(f, &format!("s={} never (reported)", l.scale), l.never.as_ref())?;
            write_diff(f, &format!("s={} value drivers' came up", l.scale), l.drivers_up.as_ref())?;
        }
        Ok(())
    }
}

impl fmt::Display for RankingReadout {
    /// The verdict and its clauses, then each scale's differences (reported).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} - {}: {} ({})", self.b, self.a, verdict_name(self.verdict), self.why)?;
        self.levels_only(f)
    }
}

/// Slice I1's ranking replay of the store `home` (named by its path in the rows): every labelled
/// delivery in `window` that `score` counts (the same channels, labels, versions and unreproducible
/// reasons), each check ranked once per (arm, scale) of `arms` × `scales`, and whether each delivery's
/// lesson is shown. The fidelity and judged channels are the identity's (arm Today at scale 1, as
/// `score` counts it). At scale `s` a pool check's budget is ⌊logged · s⌋ and the early cap
/// `EARLY_CAP` above s = 0.5, `EARLY_CAP / 2` at or below it; s = 1 replays today's checks exactly. 0
/// model calls.
///
/// Cost: as `score` without candidates, O(C · (L + R + context)) to load, place, derive and index each
/// check once (the BM25 index and line costs are built once per check: no arm changes a wording), then
/// per check and (arm, scale) the weights swapped in O(L) and one ranking and fill, O(L log L): in all
/// O(C · (L + R + context) + C · A · S · L log L), plus O(R + L) once for the value drivers.
///
/// # Errors
/// `Scale` for a scale outside (0, 1]; else as `replay`.
pub fn score_ranking(home: &Path, window: Window, arms: &[Ranking], scales: &[f64]) -> Result<RankingScore, ReplayError> {
    if let Some(&s) = scales.iter().find(|s| !(**s > 0.0 && **s <= 1.0)) {
        return Err(ReplayError::Scale(s));
    }
    let name = home.to_string_lossy();
    Ok(ranking_pass(home, window, arms, scales, &name, false)?.finish())
}

/// Slice I2's feature dump of the store `home` for the ranking window `window`: every labelled delivery
/// before the window's end (all the store's history, not only the window) replayed as arm Today at
/// scale 1, the features (`features`) of its lesson as its check ranked it (`FeatureRow`). The rows
/// before `window.from_ms` are the fit's (eval/importance/importance.py `rank-fit`, `fit_before_ms`);
/// the window's own read the model's calibration. 0 model calls.
///
/// Cost: as `score_ranking` over the longer span with one arm and one scale, plus O(L log L) per check
/// to rank it once more for the features.
///
/// # Errors
/// As `replay`.
pub fn score_features(home: &Path, window: Window) -> Result<Vec<FeatureRow>, ReplayError> {
    let name = home.to_string_lossy();
    let all = Window { from_ms: i64::MIN, to_ms: window.to_ms };
    let ranked = ranking_pass(home, all, std::slice::from_ref(&TODAY), &[1.0], &name, true)?;
    Ok(ranked.dump.unwrap_or_default().into_iter().map(|r| FeatureRow { window_from_ms: window.from_ms, ..r }).collect())
}

/// One ranking pass of the store `home` (named `name` in the rows) over `window`: each check of its
/// labelled deliveries ranked once per (arm, scale), and with `dump` the features of each delivery
/// (`Ranked::dump`). Scales are checked by the caller.
fn ranking_pass<'s>(home: &Path, window: Window, arms: &'s [Ranking], scales: &'s [f64], name: &'s str, dump: bool) -> Result<Ranked<'s>, ReplayError> {
    each_check(
        home,
        window,
        |world| {
            let mut r = Ranked::new(name, arms, scales, value_drivers(world, window.from_ms));
            r.dump = dump.then(Vec::new);
            r
        },
        |world, rows, files, ds, acc| {
            let Some(first) = ds.first() else { return };
            let result = files.ok_or(Unreproducible::NoState).and_then(|f| {
                route(rows, first).and_then(|row| match row {
                    None => early_rank(world, f, ds, acc),
                    Some(row) => pool_rank(world, row, f, ds, acc),
                })
            });
            if let Err(why) = result {
                ds.iter().for_each(|d| acc.miss(d, why));
            }
        },
    )
}

/// The value drivers of the store (`RankingRow::value_driver`): its lessons' memory derived over the
/// outcomes before `from_ms`, without a session. O(R + L log L).
fn value_drivers(world: &World, from_ms: i64) -> HashSet<String> {
    let lessons = conscience::load_store_unweighted(&world.lessons, None);
    let upto = world.view.partition_point(|o| o.ms < from_ms);
    drivers_of(&crate::memory::derive(world.view.get(..upto).unwrap_or_default(), &lessons, None))
}

/// The lessons of `memory` with ≥ 1 changed result whose value mean is ≥ the median value mean over the
/// lessons with ≥ 1 judged result (changed, ignored, corrected or vetoed; the mean of the middle two for
/// an even count). O(L log L).
fn drivers_of(memory: &HashMap<String, Memory>) -> HashSet<String> {
    let mut means: Vec<f64> = memory.values().filter(|m| m.changed + m.ignored + m.corrected + m.vetoed > 0).map(Memory::value_mean).collect();
    means.sort_by(f64::total_cmp);
    let n = means.len();
    let median = match (means.get(n.saturating_sub(1) / 2), means.get(n / 2)) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        _ => return HashSet::new(),
    };
    memory.iter().filter(|(_, m)| m.changed > 0 && m.value_mean() >= median).map(|(id, _)| id.clone()).collect()
}

/// Arm Today, for a pass whose arms lack it (`Ranked::new`).
static TODAY: Ranking = Ranking::Today;

/// One `score_ranking` pass: its arms (Today appended when the caller's lack it, for the totals'
/// comparison) and scales, the value drivers, the identity's fidelity units, the rows and the totals.
struct Ranked<'s> {
    store: &'s str,
    /// The caller's arms, then Today when they lack it: rows and totals read the first `shown` only.
    arms: Vec<&'s Ranking>,
    shown: usize,
    today: usize,
    scales: &'s [f64],
    drivers: HashSet<String>,
    fid: Tally,
    rows: Vec<RankingRow>,
    totals: Vec<ArmTotals>,
    /// The feature dump's rows (`score_features`); None when the pass keeps none.
    dump: Option<Vec<FeatureRow>>,
}

impl<'s> Ranked<'s> {
    fn new(store: &'s str, arms: &'s [Ranking], scales: &'s [f64], drivers: HashSet<String>) -> Ranked<'s> {
        let mut all: Vec<&Ranking> = arms.iter().collect();
        let today = arms.iter().position(|a| *a == Ranking::Today).unwrap_or_else(|| {
            all.push(&TODAY);
            arms.len()
        });
        let totals = arms.iter().flat_map(|a| scales.iter().map(|&scale| ArmTotals { arm: a.name().into(), scale, ..ArmTotals::default() })).collect();
        Ranked { store, arms: all, shown: arms.len(), today, scales, drivers, fid: Tally::default(), rows: Vec::new(), totals, dump: None }
    }

    /// Keeps the feature rows of a check's deliveries `ds` when the pass dumps them: a delivery the
    /// replay placed (`known`) with what `ranked_at` gives for its lesson (its score, line tokens and
    /// features where its check ranked it, None where it did not), the others not ok. O(D · known).
    fn dump(&mut self, ds: &[&Delivery], known: &[&Delivery], ranked_at: impl Fn(&str) -> Option<(f64, usize, Features)>) {
        let Some(out) = self.dump.as_mut() else { return };
        for d in ds {
            let ok = known.iter().any(|k| k.lesson == d.lesson);
            let at = if ok { ranked_at(d.lesson) } else { None };
            out.push(FeatureRow::of(self.store, d, ok, at));
        }
    }

    fn row(&mut self, d: &Delivery, ok: bool, reached: Vec<bool>) {
        self.rows.push(RankingRow {
            store: self.store.to_string(),
            session: d.session.to_string(),
            check: d.check.to_string(),
            lesson: d.lesson.to_string(),
            channel: d.channel,
            class: d.class,
            value_driver: self.drivers.contains(d.lesson),
            ok,
            reached,
        });
    }

    /// A delivery the replay could not run, as `score` counts it.
    fn miss(&mut self, d: &Delivery, why: Unreproducible) {
        self.fid.miss(d, why);
        self.row(d, false, vec![false; self.shown * self.scales.len()]);
        if let Some(out) = self.dump.as_mut() {
            out.push(FeatureRow::of(self.store, d, false, None));
        }
    }

    /// What a check shows per (arm, scale), at `arm * scales + scale` over every arm (Today's included):
    /// each arm's weights swapped into `cs` (from Today's there, `memory` and `session`), then `show` at
    /// each scale with the arm's key (`Ranking::key`; None: the score) (None: the gate skips). `cs` is
    /// left at Today's weights. O(A · (L + S · show)).
    fn shows(
        &self,
        cs: &mut [Challenge],
        memory: &HashMap<String, Memory>,
        session: &str,
        mut show: impl FnMut(&[Challenge], f64, Option<&dyn RankKey>) -> Option<HashSet<String>>,
    ) -> Vec<Option<HashSet<String>>> {
        let today: Vec<(f64, f64)> = cs.iter().map(|c| (c.weight, c.explore)).collect();
        let mut out = Vec::with_capacity(self.arms.len() * self.scales.len());
        for arm in &self.arms {
            for (c, &t) in cs.iter_mut().zip(&today) {
                (c.weight, c.explore) = arm.weights(c, t, memory.get(&c.id), session);
            }
            out.extend(self.scales.iter().map(|&s| show(cs, s, arm.key())));
        }
        for (c, &(w, e)) in cs.iter_mut().zip(&today) {
            (c.weight, c.explore) = (w, e);
        }
        out
    }

    /// Records one replayed check: each delivery of `ds` the replay placed (`known`) reached by the
    /// identity (`identity`) or not, and under each (arm, scale) (`shows`); the others missed already.
    /// The totals against Today at the same scale, a lesson's tokens `cost` of its id; `gated` for a
    /// pool check (early has no gate). O(D · A · S + Σ shown).
    fn record(
        &mut self,
        ds: &[&Delivery],
        known: &[&Delivery],
        identity: &HashSet<String>,
        shows: &[Option<HashSet<String>>],
        cost: impl Fn(&str) -> usize,
        gated: bool,
    ) {
        let n = self.scales.len();
        for d in ds {
            if known.iter().any(|k| k.lesson == d.lesson) {
                let a = identity.contains(d.lesson);
                self.fid.reached(d, false, a, a, None);
                let reached = shows.iter().take(self.shown * n).map(|s| s.as_ref().is_some_and(|s| s.contains(d.lesson))).collect();
                self.row(d, true, reached);
            } else {
                self.row(d, false, vec![false; self.shown * n]);
            }
        }
        let empty = HashSet::new();
        let tokens = |of: &HashSet<String>, not: &HashSet<String>| of.iter().filter(|id| !not.contains(*id)).map(|id| cost(id)).sum::<usize>();
        for (k, t) in self.totals.iter_mut().enumerate() {
            let (Some(arm), Some(today)) = (shows.get(k), shows.get(self.today * n + k % n)) else { continue };
            let (a, b) = (arm.as_ref().unwrap_or(&empty), today.as_ref().unwrap_or(&empty));
            t.checks += 1;
            t.tokens_shown += tokens(a, &empty);
            t.tokens_added += tokens(a, b);
            t.tokens_dropped += tokens(b, a);
            if gated {
                t.gate_opens += usize::from(arm.is_some());
                t.gate_opens_added += usize::from(arm.is_some() && today.is_none());
                t.gate_opens_lost += usize::from(arm.is_none() && today.is_some());
            }
        }
    }

    fn finish(self) -> RankingScore {
        let channels = channel_rows(self.fid.units.iter());
        let judged = judged_of(&channels);
        let labelled = self.fid.units.len();
        let reached = self.fid.units.iter().filter(|u| u.ok && u.a).count();
        RankingScore {
            arms: self.arms.iter().take(self.shown).map(|a| a.name().to_string()).collect(),
            scales: self.scales.to_vec(),
            channels,
            judged,
            fidelity: (labelled > 0).then(|| share(reached, labelled)),
            unreproducible: self.fid.missing,
            totals: self.totals,
            rows: self.rows,
        }
    }
}

/// The index of each lesson of `cs` by id. O(L).
fn ids_of(cs: &[Challenge]) -> HashMap<&str, usize> {
    cs.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect()
}

/// An early check under every (arm, scale): placed as `early_score` places it, its BM25 index built
/// once, each arm's ranking from it at each scale's cap.
fn early_rank(world: &World, f: &SessionFiles, ds: &[&Delivery], acc: &mut Ranked) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let (context, topics) = early_inputs(&f.ctx, first.check)?;
    let (mut cs, mut undated, memory) = world.at_memory(first.session, &f.place, first.ms);
    let live = early_versions(world, &mut cs, &mut undated, first.ms, ds, &mut acc.fid);
    acc.fid.diagnostics.facets_undated += usize::from(any_undated(&cs, &undated));
    let done = crate::hook::had_in(context);
    let known: Vec<&Delivery> = live.iter().map(|(d, _)| *d).collect();
    let ix = EarlyIndex::new(&cs, &conscience::work_text(context));
    let ranked = ix.ranked(&cs);
    let identity = early_delivered_from(&cs, &ranked, &topics, &done);
    if acc.dump.is_some() {
        let at = CheckAt { early: true, top: early_top(&ranked, &topics).unwrap_or(0.0), vector: &[], q: None };
        acc.dump(ds, &known, |id| ranked_features(&ranked, at, id, crate::whole::cost));
    }
    let shows = acc.shows(&mut cs, &memory, first.session, |cs, s, key| Some(early_delivered_keyed(cs, &ix.ranked(cs), &topics, &done, early_cap(s), key)));
    let at = ids_of(&cs);
    let cost = |id: &str| at.get(id).and_then(|&i| cs.get(i)).map_or(0, crate::whole::cost);
    acc.record(ds, &known, &identity, &shows, cost, false);
    Ok(())
}

/// The score, line tokens and features (`features`) of lesson `id` where `ranked` (a check's ranking at
/// `at`, best first) holds it; None where the check did not rank it (no match, out of scope, a
/// dormant lesson not recalled, a standing lesson early). O(L).
fn ranked_features(ranked: &[(f64, &Challenge)], at: CheckAt, id: &str, cost: impl Fn(&Challenge) -> usize) -> Option<(f64, usize, Features)> {
    let &(score, c) = ranked.iter().find(|(_, c)| c.id == id)?;
    let tokens = cost(c);
    Some((score, tokens, features(at, score, c, tokens)))
}

/// A pool check under every (arm, scale): its input as `pool_score` reads it, its index built once,
/// each arm's gate, ranking and fill from it at each scale's budget.
fn pool_rank(world: &World, row: &PoolRow, f: &SessionFiles, ds: &[&Delivery], acc: &mut Ranked) -> Result<(), Unreproducible> {
    let Some(first) = ds.first() else { return Ok(()) };
    let mut memory = HashMap::new();
    let mut p = pool_input_with(world, row, f, first.session, first.check, |t| {
        let (cs, undated, m) = world.at_memory(first.session, &f.place, t);
        memory = m;
        (cs, undated)
    })?;
    acc.fid.diagnostics.facets_undated += usize::from(p.undated);
    let mut cs = std::mem::take(&mut p.cs);
    let known: Vec<&Delivery> = pool_versions(world, row, &p.at, ds, &mut acc.fid).into_iter().map(|(d, _)| d).collect();
    let ix = PoolIndex::new(&cs, &p);
    let identity = pool_shown_in(&cs, &p, &ix).unwrap_or_default();
    if acc.dump.is_some() {
        let ranked = conscience::rank_raw_in(&cs, ix.work.scores(0.0), &ix.scope_names, &ix.successors);
        let at = pool_at(&ranked, &p);
        acc.dump(ds, &known, |id| ranked_features(&ranked, at, id, |c| ix.cost(&cs, c)));
    }
    let shows = acc.shows(&mut cs, &memory, first.session, |cs, s, key| {
        p.budget = scaled(row.budget, s);
        pool_shown_keyed(cs, &p, &ix, key)
    });
    let at = ids_of(&cs);
    let cost = |id: &str| at.get(id).and_then(|&i| ix.costs.get(i)).copied().unwrap_or(0);
    acc.record(ds, &known, &identity, &shows, cost, true);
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
    bootstrap_with(strata, RESAMPLES)
}

/// `bootstrap` at `resamples` resamples (rank_ope.rs's cheap mode draws fewer). O(resamples ×
/// sessions).
pub(crate) fn bootstrap_with(strata: &[Vec<(f64, f64)>], resamples: usize) -> (f64, f64) {
    let mut rng = crate::memory::Rng::new(SEED);
    let mut values: Vec<f64> = Vec::with_capacity(resamples);
    for _ in 0..resamples {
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
pub const USAGE: &str = "usage: borg debug wording --store DIR [--before MS] [--copied-from DIR] [--store DIR ...] [--json]
       borg debug wording --ranking --store DIR [--before MS] [--store DIR ...] [--budget-scale 1,0.75,0.5] [--consequence DIR=FILE ...] [--model DIR=FILE ...] [--features FILE] [--out FILE]";

/// `--ranking`'s budget scales without `--budget-scale` (the pre-registration's s levels).
pub const SCALES: [f64; 3] = [1.0, 0.75, 0.5];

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
    #[error("{0} needs --ranking")]
    NeedsRanking(String),
    #[error("{0} does not apply to --ranking")]
    NotRanking(String),
    #[error("--budget-scale {0}: each scale a number in (0, 1], comma-separated")]
    Scale(String),
    #[error("--consequence {0}: not DIR=FILE")]
    Consequence(String),
    #[error("--consequence names {0}, which is no --store")]
    ConsequenceStore(String),
    #[error("--consequence is given for some stores and not for {0}: the arms must be the same for every store")]
    ConsequenceMissing(String),
    #[error("--model {0}: not DIR=FILE")]
    Model(String),
    #[error("--model names {0}, which is no --store")]
    ModelStore(String),
    #[error("--model is given for some stores and not for {0}: the arms must be the same for every store")]
    ModelMissing(String),
}

/// The command line: the stores, `--json`, and `--ranking` with its options.
#[derive(Debug, Default, PartialEq)]
struct Args<'a> {
    stores: Vec<StoreArg<'a>>,
    json: bool,
    ranking: bool,
    /// `--budget-scale`, None without it (`SCALES`).
    scales: Option<Vec<f64>>,
    /// `--consequence DIR=FILE`, in the order given.
    consequence: Vec<(&'a str, &'a str)>,
    /// `--model DIR=FILE` (Slice I2's learned arm), in the order given.
    model: Vec<(&'a str, &'a str)>,
    /// `--features FILE`: Slice I2's feature dump (`score_features`).
    features: Option<&'a str>,
    out: Option<&'a str>,
}

/// The command line `args`. Options before the first `--store` are an error, so no option silently
/// applies to the wrong store; `--ranking`'s own options apply to the whole run and need it. O(args).
fn parse_args<'a>(args: &[&'a str]) -> Result<Args<'a>, ArgsError> {
    let mut a = Args::default();
    let mut it = args.iter().copied();
    while let Some(flag) = it.next() {
        match flag {
            "--json" => a.json = true,
            "--ranking" => a.ranking = true,
            _ => {
                let value = it.next().ok_or_else(|| ArgsError::Missing(flag.into()))?;
                match flag {
                    "--budget-scale" => a.scales = Some(parse_scales(value)?),
                    "--consequence" => a.consequence.push(dir_file(value).ok_or_else(|| ArgsError::Consequence(value.into()))?),
                    "--model" => a.model.push(dir_file(value).ok_or_else(|| ArgsError::Model(value.into()))?),
                    "--features" => a.features = Some(value),
                    "--out" => a.out = Some(value),
                    _ => set_option(&mut a.stores, flag, value)?,
                }
            }
        }
    }
    if a.stores.is_empty() {
        return Err(ArgsError::NoStore);
    }
    check_mode(&a)?;
    Ok(a)
}

/// `DIR=FILE`, both parts non-empty (`--consequence`, `--model`). O(value).
fn dir_file(value: &str) -> Option<(&str, &str)> {
    value.split_once('=').filter(|(d, f)| !d.is_empty() && !f.is_empty())
}

/// Whether every option given belongs to the mode: `--budget-scale`, `--consequence`, `--model`,
/// `--features` and `--out` need `--ranking`; `--json` and `--copied-from` are tier 1's only. O(stores).
fn check_mode(a: &Args) -> Result<(), ArgsError> {
    let first = |given: &[(&str, bool)]| given.iter().find(|(_, g)| *g).map(|(flag, _)| (*flag).to_string());
    if a.ranking {
        first(&[("--json", a.json), ("--copied-from", a.stores.iter().any(|s| s.copied_from.is_some()))]).map_or(Ok(()), |f| Err(ArgsError::NotRanking(f)))
    } else {
        first(&[
            ("--budget-scale", a.scales.is_some()),
            ("--consequence", !a.consequence.is_empty()),
            ("--model", !a.model.is_empty()),
            ("--features", a.features.is_some()),
            ("--out", a.out.is_some()),
        ])
        .map_or(Ok(()), |f| Err(ArgsError::NeedsRanking(f)))
    }
}

/// `--budget-scale`'s comma-separated scales, each in (0, 1]. O(value).
fn parse_scales(value: &str) -> Result<Vec<f64>, ArgsError> {
    value.split(',').map(|v| v.trim().parse::<f64>().ok().filter(|s| *s > 0.0 && *s <= 1.0).ok_or_else(|| ArgsError::Scale(value.into()))).collect()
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
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("borg debug wording: {e}\n{USAGE}");
            return 2;
        }
    };
    if parsed.ranking {
        return ranking_main(&parsed);
    }
    let (args, json) = (parsed.stores, parsed.json);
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

/// A store's `--ranking` window (`RANKING_DAYS` before its end): the end `--before` gives, else just
/// after its latest outcome record (the copy's cutoff). None for a store without outcomes and no
/// `--before`. O(R).
fn ranking_window(home: &Path, before: Option<i64>) -> Option<Window> {
    let to_ms = match before {
        Some(ms) => ms,
        None => outcome::read(&home.join("outcomes.jsonl")).iter().map(|o| o.ms).max()?.saturating_add(1),
    };
    Some(Window { from_ms: to_ms.saturating_sub(RANKING_DAYS * 24 * 3600 * 1000), to_ms })
}

/// Why a store's `--ranking` arms cannot be made (`ranking_arms`).
#[derive(Debug, thiserror::Error)]
enum ArmsError {
    #[error(transparent)]
    Consequence(#[from] crate::memory::ConsequenceError),
    #[error(transparent)]
    Model(#[from] ModelError),
}

/// The `--ranking` arms of the store `dir` replayed over `window`: Today, TodayDerived and Value, then
/// ValueConsequence with the map its `--consequence` file gives (`memory::read_consequence`), when one
/// names it, then Learned with the model its `--model` file gives (`read_model`), when one names it.
/// Each must be fit up to `window.from_ms` exactly, so neither arm reads the window it is judged on.
/// O(n) in the files' size.
///
/// # Errors
/// As `read_consequence` and `read_model`: `Window` for a map or model fit for another window.
fn ranking_arms(dir: &str, consequence: &[(&str, &str)], model: &[(&str, &str)], window: Window) -> Result<Vec<Ranking>, ArmsError> {
    let mut arms = vec![Ranking::Today, Ranking::TodayDerived, Ranking::Value];
    if let Some((_, file)) = consequence.iter().find(|(d, _)| *d == dir) {
        arms.push(Ranking::ValueConsequence(crate::memory::read_consequence(Path::new(file), window.from_ms)?));
    }
    if let Some((_, file)) = model.iter().find(|(d, _)| *d == dir) {
        arms.push(Ranking::Learned(Box::new(read_model(Path::new(file), window.from_ms)?)));
    }
    Ok(arms)
}

/// Whether every `--consequence` and every `--model` names a `--store`, and either every store has one
/// or none does (per flag).
fn check_consequence(a: &Args) -> Result<(), ArgsError> {
    per_store(a, &a.consequence, ArgsError::ConsequenceStore, ArgsError::ConsequenceMissing)?;
    per_store(a, &a.model, ArgsError::ModelStore, ArgsError::ModelMissing)
}

/// Whether every `DIR=FILE` of `given` names a `--store` of `a` (else `unknown`), and either every
/// store has one or none does (else `missing`). O(stores · given).
fn per_store(a: &Args, given: &[(&str, &str)], unknown: fn(String) -> ArgsError, missing: fn(String) -> ArgsError) -> Result<(), ArgsError> {
    if let Some((dir, _)) = given.iter().find(|(d, _)| !a.stores.iter().any(|s| s.dir == *d)) {
        return Err(unknown((*dir).into()));
    }
    match a.stores.iter().find(|s| !given.iter().any(|(d, _)| *d == s.dir)) {
        Some(s) if !given.is_empty() => Err(missing(s.dir.into())),
        _ => Ok(()),
    }
}

/// `borg debug wording --ranking`: Slice I1's ranking replay (`score_ranking`) of each store over its
/// window (`ranking_window`), arms Today, TodayDerived, Value, with `--consequence` for every store
/// ValueConsequence and with `--model` for every store Learned (Slice I2), at each `--budget-scale`
/// (`SCALES` without it), pooled (`RankingScore::pooled`) with its pre-registered readouts
/// (`RankingRun`) into one JSON object on stdout or in `--out`, the readouts' text (PASS, FAIL or NOT
/// RUN) on stderr, or on stdout with `--out`. With `--features`, each store's feature dump
/// (`score_features`) too, one JSON line per labelled delivery before its window's end. Exit code: 0
/// written (whatever the verdict), 1 when a store or file cannot be read or written or a consequence map
/// or model was fit for another window than its store's (`ranking_arms`), 2 for a usage error.
fn ranking_main(a: &Args) -> i32 {
    if let Err(e) = check_consequence(a) {
        eprintln!("borg debug wording: {e}\n{USAGE}");
        return 2;
    }
    let scales = a.scales.clone().unwrap_or_else(|| SCALES.to_vec());
    let mut pooled: Option<RankingScore> = None;
    let mut dumped = String::new();
    for s in &a.stores {
        let home = Path::new(s.dir);
        let Some(window) = ranking_window(home, s.before) else {
            eprintln!("borg debug wording: {}: no outcomes and no --before: no window to replay", s.dir);
            return 1;
        };
        let arms = match ranking_arms(s.dir, &a.consequence, &a.model, window) {
            Ok(arms) => arms,
            Err(e) => {
                eprintln!("borg debug wording: {e}");
                return 1;
            }
        };
        let scored = score_ranking(home, window, &arms, &scales).and_then(|r| match pooled.take() {
            Some(p) => p.pooled(r),
            None => Ok(r),
        });
        match scored {
            Ok(r) => pooled = Some(r),
            Err(e) => {
                eprintln!("borg debug wording: {e}");
                return 1;
            }
        }
        if a.features.is_some() {
            match score_features(home, window).map_err(|e| e.to_string()).and_then(|rows| jsonl_of(&rows).map_err(|e| e.to_string())) {
                Ok(text) => dumped.push_str(&text),
                Err(e) => {
                    eprintln!("borg debug wording: {e}");
                    return 1;
                }
            }
        }
    }
    if let Some(file) = a.features
        && let Err(e) = std::fs::write(file, dumped)
    {
        eprintln!("borg debug wording: cannot write {file}: {e}");
        return 1;
    }
    let score = pooled.unwrap_or_default();
    let run = RankingRun::of(&score);
    let json = match serde_json::to_string_pretty(&run) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("borg debug wording: {e}");
            return 1;
        }
    };
    match a.out {
        Some(out) => match std::fs::write(out, json + "\n") {
            Ok(()) => {
                print!("{run}");
                0
            }
            Err(e) => {
                eprintln!("borg debug wording: cannot write {out}: {e}");
                1
            }
        },
        None => {
            println!("{json}");
            eprint!("{run}");
            0
        }
    }
}

/// `rows` as JSON lines, each ended by a newline. O(rows).
fn jsonl_of<T: Serialize>(rows: &[T]) -> Result<String, serde_json::Error> {
    let mut out = String::new();
    for r in rows {
        out.push_str(&serde_json::to_string(r)?);
        out.push('\n');
    }
    Ok(out)
}

/// `--ranking`'s output: the pre-registered readouts (`RankingScore::decide`) beside the pooled pass
/// whose rows they read. The two reported readouts that need data outside the replay, B − A per
/// severity tier and over I0's rare-but-decisive lessons, are eval/importance/importance.py
/// `ranking-report` over these rows.
#[derive(Debug, Serialize)]
struct RankingRun<'a> {
    /// B1 against A: the decision.
    decision: RankingReadout,
    /// B2 against B1 (it replaces B1 only when this passes too); None without `--consequence`.
    consequence: Option<RankingReadout>,
    /// A′ against A (fidelity, reported).
    derived: RankingReadout,
    /// L against A (Slice I2), printed without a verdict: its bars are not Slice I1's, so its decision
    /// is eval/importance/importance.py `i2` over the rows; None without `--model`.
    #[serde(skip)]
    learned: Option<RankingReadout>,
    #[serde(flatten)]
    score: &'a RankingScore,
}

impl<'a> RankingRun<'a> {
    /// The readouts of `score`. O(arms · S · (rows + RESAMPLES · sessions)).
    fn of(score: &'a RankingScore) -> RankingRun<'a> {
        let (today, value, consequence) = (Ranking::Today.name(), Ranking::Value.name(), Ranking::ValueConsequence(HashMap::new()).name());
        RankingRun {
            decision: score.decide(value, today),
            consequence: score.arms.iter().any(|a| a == consequence).then(|| score.decide(consequence, value)),
            derived: score.decide(Ranking::TodayDerived.name(), today),
            learned: score.arms.iter().any(|a| a == LEARNED).then(|| score.decide(LEARNED, today)),
            score,
        }
    }
}

impl fmt::Display for RankingRun<'_> {
    /// The decision, then B2 against B1 and A′ against A (reported).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "ranking replay, Slice I1 (0 tokens), judged channels: {}", self.score.judged.iter().map(|c| c.name()).collect::<Vec<_>>().join(", "))?;
        write!(f, "decision: {}", self.decision)?;
        if let Some(c) = &self.consequence {
            write!(f, "consequence (decides only after a PASS above): {c}")?;
        }
        write!(f, "fidelity (reported): ")?;
        self.derived.write_levels(f)?;
        if let Some(l) = &self.learned {
            write!(f, "learned (reported; Slice I2's verdict is importance.py i2): ")?;
            l.write_levels(f)?;
        }
        Ok(())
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
            .filter(|o| Label::of_kind(&o.kind).is_some() && o.channel != outcome::PLACEBO)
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
        let Args { stores, json, .. } = parse_args(&["--store", "a", "--before", "5", "--store", "b", "--copied-from", "a", "--json"]).unwrap();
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
        let d = |channel| Delivery { session: S, check: "C", lesson: "F", channel, class: Class::Never, label: Label::NotArisen, ms: 0, ver: None, rel: None };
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

    /// Slice I1 on a real store copy (`BORG_WORDING_STORE`): arms Today, TodayDerived and Value at
    /// `SCALES` over `[T − BORG_WORDING_HOURS, T)` (T: `BORG_WORDING_NOW` or now; 28 days without it),
    /// the small-window tracer before the full `--ranking` run. Prints the readouts; the JSON goes to
    /// `BORG_WORDING_OUT`.
    #[test]
    #[ignore = "reads a real store copy named by BORG_WORDING_STORE"]
    fn real_store_ranking() {
        let Some(home) = std::env::var_os("BORG_WORDING_STORE").map(PathBuf::from) else { return };
        let now = std::env::var("BORG_WORDING_NOW").ok().and_then(|v| v.parse().ok()).unwrap_or_else(crate::learn::now_ms);
        let hours: i64 = std::env::var("BORG_WORDING_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(RANKING_DAYS * 24);
        let window = Window { from_ms: now - hours * 3600 * 1000, to_ms: now };
        let r = score_ranking(&home, window, &[Ranking::Today, Ranking::TodayDerived, Ranking::Value], &SCALES).unwrap();
        let run = RankingRun::of(&r);
        print!("{run}");
        if let Some(out) = std::env::var_os("BORG_WORDING_OUT") {
            std::fs::write(out, serde_json::to_string_pretty(&run).unwrap()).unwrap();
        }
    }

    // ---- Slice I1: ranking arms ----

    /// `rec` in session `session`.
    fn rec_in(session: &str, kind: &str, check: &str, lesson: &str, ms: i64) -> String {
        let mut v: serde_json::Value = serde_json::from_str(&rec(kind, "live", check, lesson, ms)).unwrap();
        v["session"] = session.into();
        v.to_string()
    }

    /// The weights P1's pool row logs: LX 1.5, LY 0.6, each filler 1.0.
    fn p1_weights() -> Vec<f64> {
        [1.5, 0.6].into_iter().chain(std::iter::repeat_n(1.0, 18)).collect()
    }

    /// P1's pool row: LX, LY and the 18 fillers eligible at their current wording, at weights `w`, a
    /// budget of 2¼ of LX's lines (LX and LY fit, one of them at half of it), no exploration share.
    fn write_p1(d: &Path, w: &[f64]) {
        let cs = conscience::load_unweighted(&d.join("lessons.jsonl"), None);
        let ids: Vec<&str> = cs.iter().map(|c| c.id.as_str()).collect();
        let k = crate::whole::cost(&cs[0]);
        let row = serde_json::json!({
            "v": 1, "check": "P1", "session": S, "ms": 50_000, "failed": false, "budget": 2 * k + k / 4, "s": 0.0,
            "ids": ids, "ver": cs.iter().map(Challenge::ver).collect::<Vec<_>>(), "role": vec![1; cs.len()],
            "w": w, "trust": vec![0.5; cs.len()], "flags": vec![0; cs.len()],
        });
        std::fs::write(d.join("pools.jsonl"), format!("{row}\n")).unwrap();
    }

    /// A store of one live check, P1 (stop at 49 900), delivering LX and LY (both `up`): both are the
    /// work's twenty words (the same match), with 18 fillers that match nothing in its pool. Before it,
    /// each in its own session, LX was changed once and ignored five times (value mean 2/8), LY changed
    /// twice (3/4): the row's weights (`p1_weights`) put the frequent low-value LX first.
    fn pressure(name: &str) -> PathBuf {
        let d = tmp(name);
        let mut lessons = vec![lesson("LX", &format!("{WORDS}?"), &[]), lesson("LY", &format!("{WORDS}?"), &[])];
        lessons.extend((0..18).map(|i| lesson(&format!("F{i:02}"), &format!("filler kitchen sink number{i}?"), &[])));
        std::fs::write(d.join("lessons.jsonl"), lessons.join("\n") + "\n").unwrap();
        let mut log = vec![
            rec_in("h0", outcome::CHANGED, "H0", "LX", 2000),
            rec_in("h0", outcome::CHANGED, "H0", "LY", 2000),
            rec_in("h1", outcome::CHANGED, "H1", "LY", 2100),
        ];
        log.extend((1..=5).map(|i| rec_in(&format!("h{i}"), outcome::IGNORED, &format!("H{i}"), "LX", 2000 + 100 * i)));
        log.push(rec(outcome::GRADED, "live", "P1", "LX", 50_000));
        for id in ["LX", "LY"] {
            log.push(rec(outcome::ASKED, "live", "P1", id, 50_200));
            log.push(rec(outcome::CHANGED, "live", "P1", id, 50_300));
        }
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        write_p1(&d, &p1_weights());
        let state = d.join("state");
        std::fs::write(crate::hook::state_file_in(&state, S), format!("work: {WORDS}\n#borg-checking @P1\n")).unwrap();
        std::fs::write(crate::hook::state_file_in(&state, S).with_extension("edits"), "#borg-proposal P1 done with the work\n").unwrap();
        d
    }

    /// The window of the pressure store's check, after its history.
    const P1_WINDOW: Window = Window { from_ms: 40_000, to_ms: i64::MAX };

    /// Each lesson's memory at P1, as the replay derives it there (`World::at_memory`).
    fn memory_at_p1(d: &Path) -> HashMap<String, Memory> {
        memory_at(d, 49_900)
    }

    /// Each lesson's memory in session `S` at `t`, as the replay derives it there (`World::at_memory`).
    fn memory_at(d: &Path, t: i64) -> HashMap<String, Memory> {
        let pools_text = read_or_empty(&crate::pools::path(d)).unwrap();
        let rows = rows(&pools_text);
        let (local, team) = outcome::team_parts(&d.join("lessons.jsonl"), outcome::on());
        let none = HashMap::new();
        let store = Store { name: "", home: d, rewrites: &none, cutoff_ms: 0 };
        let world = World::new(&store, &rows, &local, team).unwrap();
        world.at_memory(S, "", t).2
    }

    /// Lesson `id`'s reach per (arm, scale) in `r` (its one row).
    fn reach_of(r: &RankingScore, id: &str) -> Vec<bool> {
        let rows: Vec<&RankingRow> = r.rows.iter().filter(|row| row.lesson == id).collect();
        assert_eq!(rows.len(), 1, "{id}: {:?}", r.rows);
        rows[0].reached.clone()
    }

    /// The oracle: arm Today at scale 1 reaches exactly the deliveries `score`'s stored wording reaches,
    /// channel by channel, with the same unreproducible ones, on every fixture; its rows sum to them.
    #[test]
    fn today_at_scale_one_reaches_what_score_reaches() {
        let blind = store("rank-oracle-blind");
        std::fs::write(blind.join("pools.jsonl"), "").unwrap();
        for (d, window) in [(store("rank-oracle"), ALL), (blind, ALL), (pressure("rank-oracle-pressure"), P1_WINDOW)] {
            let s = score(&d, window, &HashMap::new()).unwrap();
            let r = score_ranking(&d, window, &[Ranking::Value, Ranking::Today], &[0.5, 1.0]).unwrap();
            assert_eq!((&r.channels, &r.judged, &r.unreproducible), (&s.channels, &s.judged, &s.unreproducible), "{}", d.display());
            assert!(r.channels.iter().map(|c| c.labelled).sum::<usize>() > 0);
            let today_at_one = 2 + 1;
            for c in &r.channels {
                let reached = r.rows.iter().filter(|row| row.channel == c.channel && row.ok && row.reached[today_at_one]).count();
                assert_eq!(reached, c.reached_a, "{:?} {}", c.channel, d.display());
            }
            assert_eq!(r.rows.len(), r.channels.iter().map(|c| c.labelled).sum::<usize>());
            assert!(r.rows.iter().filter(|row| !row.ok).all(|row| row.reached.iter().all(|b| !b)), "an unreproducible delivery reaches nothing");
            assert_eq!((r.arms.as_slice(), r.totals.len()), (&["value".to_string(), "today".to_string()][..], 4));
            let today = &r.totals[today_at_one];
            assert_eq!((today.tokens_added, today.tokens_dropped, today.gate_opens_added, today.gate_opens_lost), (0, 0, 0, 0), "Today against itself");
        }
    }

    /// An arm whose weights equal Today's (B2 with c = Today's weight over B1's) reaches what Today
    /// reaches at every scale, though B1 itself does not at half the budget.
    #[test]
    fn an_arm_at_todays_weights_reaches_as_today() {
        let d = pressure("rank-same-weights");
        let memory = memory_at_p1(&d);
        let ids: Vec<String> = conscience::load_unweighted(&d.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        let c: HashMap<String, f64> = ids.iter().zip(p1_weights()).map(|(id, w)| (id.clone(), w / memory[id].value_weight(id, None))).collect();
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::ValueConsequence(c), Ranking::Value], &SCALES).unwrap();
        for id in ["LX", "LY"] {
            let reach = reach_of(&r, id);
            assert_eq!(reach[0..3], reach[3..6], "{id}: {reach:?}");
        }
        assert_ne!(reach_of(&r, "LX")[2], reach_of(&r, "LX")[8], "B1 moves the reach at half the budget");
        assert_eq!((r.totals[5].tokens_added, r.totals[5].tokens_dropped), (0, 0));
    }

    /// Under Today, half the budget never reaches more than the whole where it binds; and there the
    /// frequent low-value LX (logged first) displaces the rare high-value LY, which B1 keeps instead.
    #[test]
    fn under_pressure_today_keeps_the_frequent_lesson_and_value_the_valuable_one() {
        let d = pressure("rank-pressure");
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Value], &[1.0, 0.5]).unwrap();
        let (x, y) = (reach_of(&r, "LX"), reach_of(&r, "LY"));
        assert_eq!((x[0], y[0], x[2], y[2]), (true, true, true, true), "the logged budget shows both in both arms");
        let at = |k: usize| usize::from(x[k]) + usize::from(y[k]);
        assert!(at(1) <= at(0) && at(1) < 2, "half the budget binds and reaches no more: {x:?} {y:?}");
        assert_eq!((x[1], y[1]), (true, false), "Today at half: LX displaces LY");
        assert_eq!((x[3], y[3]), (false, true), "Value at half: LY keeps its slot");
        let (today, value) = (&r.totals[1], &r.totals[3]);
        assert_eq!(today.tokens_shown, value.tokens_shown, "the same line cost, another lesson");
        assert!(value.tokens_added > 0 && value.tokens_added == value.tokens_dropped, "{value:?}");
        assert_eq!((value.gate_opens, value.gate_opens_added, value.gate_opens_lost, value.checks), (1, 0, 0, 1));
        // At s = 0.75 the pool budget ⌊2¼ · 0.75⌋ = 1 11/16 lines still binds: one lesson, as at half.
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Value], &SCALES).unwrap();
        let (x, y) = (reach_of(&r, "LX"), reach_of(&r, "LY"));
        assert_eq!((x[1], y[1]), (true, false), "Today at 0.75: LX displaces LY");
        assert_eq!((x[4], y[4]), (false, true), "Value at 0.75: LY keeps its slot");
        assert_eq!((x[0], y[0], x[3], y[3]), (true, true, true, true), "s = 1 shows both: {x:?} {y:?}");
    }

    /// A value driver: changed before the window and a value mean at or above the store's median over
    /// the lessons judged before it. LY (3/4) is one; LX (2/8, below the median 1/2) is not; the
    /// fillers have no result. Results inside the window do not count.
    #[test]
    fn value_drivers_are_fixed_from_the_results_before_the_window() {
        let d = pressure("rank-drivers");
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today], &[1.0]).unwrap();
        let driver = |id: &str| r.rows.iter().find(|row| row.lesson == id).map(|row| row.value_driver);
        assert_eq!((driver("LX"), driver("LY")), (Some(false), Some(true)));
        let m = |changed: u32, ignored: u32| Memory { changed, ignored, ..memory_at_p1(&d)["F00"].clone() };
        let even: HashMap<String, Memory> =
            [("a", m(1, 0)), ("b", m(1, 3)), ("c", m(0, 1)), ("d", m(1, 1)), ("e", m(0, 0))].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        // Judged: a 2/3, b 2/6, c 1/3, d 2/4: median (1/3 + 1/2) / 2; e has none and is no driver.
        let mut drivers: Vec<String> = drivers_of(&even).into_iter().collect();
        drivers.sort_unstable();
        assert_eq!(drivers, ["a", "d"]);
        assert!(drivers_of(&HashMap::new()).is_empty());
        // Its window's own results never make a driver: before the history, none is.
        let early = score_ranking(&d, Window { from_ms: 1000, to_ms: i64::MAX }, &[Ranking::Today], &[1.0]).unwrap();
        assert!(early.rows.iter().all(|row| !row.value_driver), "{:?}", early.rows);
    }

    /// A′ (the weight derived at the check) reaches as A when the row logged the derived weights, and
    /// moves where it logged others.
    #[test]
    fn today_derived_equals_today_at_derived_row_weights() {
        let d = pressure("rank-derived");
        let logged = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::TodayDerived], &[1.0, 0.5]).unwrap();
        assert_ne!(reach_of(&logged, "LX")[1], reach_of(&logged, "LX")[3], "the row's weights are not the derived ones");
        let memory = memory_at_p1(&d);
        let ids: Vec<String> = conscience::load_unweighted(&d.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        let derived: Vec<f64> = ids.iter().map(|id| memory[id].weight(id, None)).collect();
        write_p1(&d, &derived);
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::TodayDerived], &[1.0, 0.5]).unwrap();
        for row in &r.rows {
            assert_eq!(row.reached[0..2], row.reached[2..4], "{row:?}");
        }
        assert_eq!((r.totals[3].tokens_added, r.totals[3].tokens_dropped), (0, 0));
        let early = score_ranking(&store("rank-derived-early"), ALL, &[Ranking::Today, Ranking::TodayDerived], &[1.0]).unwrap();
        let e = early.rows.iter().find(|row| row.channel == Channel::Early).unwrap();
        assert_eq!(e.reached[0], e.reached[1], "early ranks at the derived weight in both");
    }

    /// A scale outside (0, 1] is refused; two stores' passes pool by summing, other arms do not pool.
    #[test]
    fn scales_are_checked_and_passes_pool() {
        let d = store("rank-pool");
        for bad in [0.0, 1.5, -0.5, f64::NAN] {
            assert!(matches!(score_ranking(&d, ALL, &[Ranking::Today], &[bad]), Err(ReplayError::Scale(_))), "{bad}");
        }
        assert!(matches!(score_ranking(&d.join("nowhere"), ALL, &[Ranking::Today], &[1.0]), Err(ReplayError::NoStore(_))));
        let one = score_ranking(&d, ALL, &[Ranking::Today, Ranking::Value], &SCALES).unwrap();
        let two = one.clone().pooled(one.clone()).unwrap();
        assert_eq!((two.rows.len(), two.fidelity, two.judged.clone()), (2 * one.rows.len(), one.fidelity, one.judged.clone()));
        assert!(two.channels.iter().zip(&one.channels).all(|(t, o)| t.labelled == 2 * o.labelled && t.reached_a == 2 * o.reached_a));
        assert_eq!(two.totals[0].checks, 2 * one.totals[0].checks);
        let other = score_ranking(&d, ALL, &[Ranking::Today], &SCALES).unwrap();
        assert!(matches!(one.pooled(other), Err(ReplayError::ArmsDiffer)));
        // The early cap halves at s ≤ 0.5 only; the budget floors.
        assert_eq!((early_cap(1.0), early_cap(0.51), early_cap(0.5)), (conscience::EARLY_CAP, conscience::EARLY_CAP, conscience::EARLY_CAP / 2));
        assert_eq!((scaled(12_000, 1.0), scaled(12_000, 0.75), scaled(5, 0.5)), (12_000, 9000, 2));
    }

    /// `--ranking`'s options: scales in (0, 1], DIR=FILE consequences naming a store each and given
    /// for every store or none, and none of them without `--ranking`.
    #[test]
    fn ranking_options_parse_and_need_ranking() {
        let a = parse_args(&["--ranking", "--store", "a", "--before", "9", "--budget-scale", "1,0.5", "--consequence", "a=c.json", "--out", "o.json"]).unwrap();
        assert!(a.ranking);
        assert_eq!((a.scales.clone(), a.consequence.clone(), a.out), (Some(vec![1.0, 0.5]), vec![("a", "c.json")], Some("o.json")));
        assert_eq!(a.stores, [StoreArg { dir: "a", before: Some(9), copied_from: None }]);
        assert_eq!(check_consequence(&a), Ok(()));
        assert_eq!(parse_args(&["--store", "a", "--out", "o"]), Err(ArgsError::NeedsRanking("--out".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--budget-scale", "1,0"]), Err(ArgsError::Scale("1,0".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--consequence", "a"]), Err(ArgsError::Consequence("a".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--json"]), Err(ArgsError::NotRanking("--json".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--copied-from", "b"]), Err(ArgsError::NotRanking("--copied-from".into())));
        let two = parse_args(&["--ranking", "--store", "a", "--store", "b", "--consequence", "a=c"]).unwrap();
        assert_eq!(check_consequence(&two), Err(ArgsError::ConsequenceMissing("b".into())));
        let stray = parse_args(&["--ranking", "--store", "a", "--consequence", "z=c"]).unwrap();
        assert_eq!(check_consequence(&stray), Err(ArgsError::ConsequenceStore("z".into())));
        let d = pressure("rank-window");
        assert_eq!(ranking_window(&d, None), Some(Window { from_ms: 50_301 - RANKING_DAYS * 86_400_000, to_ms: 50_301 }));
        assert_eq!(ranking_window(&d, Some(7)).map(|w| w.to_ms), Some(7));
        assert_eq!(ranking_window(&tmp("rank-window-empty"), None), None);
    }

    /// A store of one early check, E1 at 50 000 in session `S` on topic Orion, delivering the six
    /// on-topic lessons O0..O5 (the same words: the same match; all `up`). Before it: O0 changed in three
    /// sessions (value Beta(4, 1)); O1..O5 ignored once (value Beta(1, 2)) and each tested green in two
    /// sessions, which moves the belief (arm A's draw) and never the value posterior (arm B1's draw).
    fn early_pressure(name: &str) -> PathBuf {
        let d = tmp(name);
        let ids: Vec<String> = (0..6).map(|i| format!("O{i}")).collect();
        let lessons: Vec<String> = ids.iter().map(|id| lesson(id, "orion widget cache invalidation timing checked?", &["Orion"])).collect();
        std::fs::write(d.join("lessons.jsonl"), lessons.join("\n") + "\n").unwrap();
        let mut log: Vec<String> = (0..3).map(|i| rec_in(&format!("h{i}"), outcome::CHANGED, &format!("H{i}"), "O0", 2000 + 100 * i)).collect();
        for id in ids.iter().skip(1) {
            log.push(rec_in("h3", outcome::IGNORED, "H3", id, 2400));
            log.extend((0..2).map(|i| rec_in(&format!("t{i}"), outcome::TESTED, &format!("T{i}"), id, 2500 + 100 * i)));
        }
        for id in &ids {
            log.push(rec(outcome::ASKED, "early", "E1", id, 50_000));
            log.push(rec(outcome::CHANGED, "early", "E1", id, 50_300));
        }
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        let ctx = "prompt about the orion widget cache invalidation timing\n#borg-topic Orion\n#borg-early O0 @E1\n";
        std::fs::write(crate::hook::state_file_in(&d.join("state"), S), ctx).unwrap();
        d
    }

    /// The lessons of `memory` that rank first and second under `key` (all match the same, trust alike).
    fn top_two(memory: &HashMap<String, Memory>, key: impl Fn(&str, &Memory) -> f64) -> HashSet<String> {
        let mut v: Vec<(f64, &String)> = memory.iter().map(|(id, m)| (key(id, m), id)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().take(2).map(|(_, id)| id.clone()).collect()
    }

    /// Early delivery under budget pressure: the cap halves at s = 0.5 in every arm (Today shows five of
    /// the six at s = 1 and two at s = 0.5), and B1 orders early lessons by the value draw: at s = 0.5 it
    /// keeps the high-value O0 and the lesson with the next value draw, not the one the belief draw (A's
    /// exploration factor) would put second.
    #[test]
    fn early_pressure_halves_the_cap_and_value_ranks_by_the_value_draw() {
        let d = early_pressure("rank-early");
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Value], &[1.0, 0.5]).unwrap();
        assert_eq!(r.rows.len(), 6);
        assert!(r.rows.iter().all(|row| row.ok && row.channel == Channel::Early), "{:?}", r.rows);
        let shown = |k: usize| -> HashSet<String> { r.rows.iter().filter(|row| row.reached[k]).map(|row| row.lesson.clone()).collect() };
        let (today_1, today_half, value_1, value_half) = (shown(0), shown(1), shown(2), shown(3));
        assert_eq!((today_1.len(), today_half.len(), value_1.len(), value_half.len()), (conscience::EARLY_CAP, 2, conscience::EARLY_CAP, 2));
        let memory = memory_at(&d, 50_000);
        let value_draw = top_two(&memory, |id, m| crate::memory::draw(m.value_alpha(), m.value_beta(), crate::memory::seed(S, id)));
        let belief_ratio =
            top_two(&memory, |id, m| (0.5 + m.value_mean()) * (0.5 + crate::memory::draw(m.alpha(), m.beta(), crate::memory::seed(S, id))) / (0.5 + m.mean()));
        assert_ne!(value_draw, belief_ratio, "the fixture orders the two draws apart");
        assert_eq!(value_half, value_draw);
        assert!(value_half.contains("O0"), "{value_half:?}");
    }

    /// B2 at an early check: a lesson B1 leaves out at s = 0.5 takes a slot when its consequence `c`
    /// lifts it just above B1's best; a lesson missing from the map counts as 1, so with every other `c` at 1 the rest of the
    /// ranking is B1's.
    #[test]
    fn early_value_consequence_multiplies_the_value_weight() {
        let d = early_pressure("rank-early-b2");
        let memory = memory_at(&d, 50_000);
        let value_draw = top_two(&memory, |id, m| crate::memory::draw(m.value_alpha(), m.value_beta(), crate::memory::seed(S, id)));
        let mut out: Vec<&String> = memory.keys().filter(|id| !value_draw.contains(*id)).collect();
        out.sort_unstable();
        let boosted = out[0].clone();
        // Just above the best B1 weight: a large `c` would push the rest below the relative bar.
        let session = |id: &str| memory[id].value_weight(id, Some(S));
        let best = value_draw.iter().map(|id| session(id)).fold(0.0, f64::max);
        let c = HashMap::from([(boosted.clone(), 1.01 * best / session(&boosted))]);
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Value, Ranking::ValueConsequence(c)], &[1.0, 0.5]).unwrap();
        let shown = |k: usize| -> HashSet<String> { r.rows.iter().filter(|row| row.reached[k]).map(|row| row.lesson.clone()).collect() };
        assert_eq!(shown(1), value_draw, "B1 at half: the two best value draws");
        let b2 = shown(3);
        assert!(b2.contains(&boosted) && b2.len() == 2, "B2 at half: {boosted} takes a slot, got {b2:?}");
        assert!(b2.iter().filter(|id| **id != boosted).all(|id| value_draw.contains(id)), "the other slot is one of B1's: {b2:?}");
        assert_eq!(shown(2).len(), conscience::EARLY_CAP, "B2 at s = 1 fills the cap");
    }

    /// A lesson whose value mean equals the median exactly is a driver (`>=`).
    #[test]
    fn a_value_mean_at_the_median_makes_a_driver() {
        let base = Memory { activation: 0.0, changed: 0, ignored: 0, corrected: 0, vetoed: 0, regretted: 0.0, tested: 0, consolidated: false, dormant: false };
        let m = |changed: u32, ignored: u32| Memory { changed, ignored, ..base.clone() };
        // a 2/3, d 2/4 = 1/2, b 2/6: the median is d's 1/2 itself.
        let odd: HashMap<String, Memory> = [("a", m(1, 0)), ("d", m(1, 1)), ("b", m(1, 3))].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!(odd["d"].value_mean(), 0.5);
        let mut drivers: Vec<String> = drivers_of(&odd).into_iter().collect();
        drivers.sort_unstable();
        assert_eq!(drivers, ["a", "d"]);
    }

    /// The driver median is over the lessons with a judged result only (changed, ignored, corrected or
    /// vetoed): unjudged lessons sit at value mean 1/2 and, counted, would pull the median down across a
    /// driver. `tested` and `regretted` are no judged results. Corrected and vetoed ones are.
    #[test]
    fn the_driver_median_counts_judged_lessons_only() {
        let base = Memory { activation: 0.0, changed: 0, ignored: 0, corrected: 0, vetoed: 0, regretted: 0.0, tested: 0, consolidated: false, dormant: false };
        let m = |changed: u32, ignored: u32| Memory { changed, ignored, ..base.clone() };
        let of = |map: &[(&str, Memory)]| {
            let memory: HashMap<String, Memory> = map.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
            let mut d: Vec<String> = drivers_of(&memory).into_iter().collect();
            d.sort_unstable();
            d
        };
        // Judged p 4/5, q 3/4, r 3/5: median q's 3/4. With the three unjudged at 1/2 counted, the median
        // would be (1/2 + 3/5) / 2 and r a driver.
        let judged = [("p", m(3, 0)), ("q", m(2, 0)), ("r", m(2, 1))];
        let unjudged = [("u0", base.clone()), ("u1", Memory { tested: 3, ..base.clone() }), ("u2", Memory { regretted: 1.0, ..base.clone() })];
        assert_eq!(judged.iter().map(|(_, m)| m.value_mean()).collect::<Vec<_>>(), [0.8, 0.75, 0.6]);
        assert!(unjudged.iter().all(|(_, m)| m.value_mean() == 0.5));
        let mut shifted: Vec<(&str, Memory)> = judged.to_vec();
        shifted.extend(unjudged.iter().cloned());
        assert_eq!(of(&shifted), ["p", "q"], "the unjudged lessons do not move the median");
        // A corrected-only (1/4) and a vetoed-only (1/5) lesson are judged: the median drops to r's 3/5.
        shifted.extend([("k", Memory { corrected: 1, ..base.clone() }), ("v", Memory { vetoed: 1, ..base.clone() })]);
        assert_eq!(of(&shifted), ["p", "q", "r"], "corrected and vetoed results count as judged");
    }

    /// The pre-registered readout on the pressure store: B1 against A passes (the value driver LY keeps
    /// its slot at s = 0.5, LX's loss is LY's gain, nothing moves at s = 1); A against B1 fails the
    /// primary clause; B1 against itself fails the primary (lower bound 0, not above).
    #[test]
    fn the_readout_passes_value_over_today_on_the_pressure_store_and_flips_the_other_way() {
        let d = pressure("rank-readout");
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::TodayDerived, Ranking::Value], &SCALES).unwrap();
        assert_eq!(r.judged, [Channel::Live]);
        let b1 = r.decide(Ranking::Value.name(), Ranking::Today.name());
        assert_eq!(b1.verdict, Verdict::Pass, "{}", b1.why);
        let p = b1.primary.as_ref().unwrap();
        assert_eq!((p.n, p.reach_a, p.reach_b, p.lo, p.hi), (1, 0.0, 1.0, 1.0, 1.0));
        let n = b1.non_inferior.as_ref().unwrap();
        assert_eq!((n.n, n.mean, n.lo), (2, 0.0, 0.0));
        assert_eq!(b1.harm.as_ref().map(|h| (h.n, h.mean)), Some((2, 0.0)));
        assert_eq!(b1.levels.iter().map(|l| l.scale).collect::<Vec<_>>(), SCALES);
        assert!(b1.levels.iter().all(|l| l.never.is_none()), "the pressure store has no never delivery");
        let a = r.decide(Ranking::Today.name(), Ranking::Value.name());
        assert_eq!((a.verdict, a.primary.as_ref().map(|p| p.lo)), (Verdict::Fail, Some(-1.0)), "{}", a.why);
        assert_eq!(r.decide(Ranking::Value.name(), Ranking::Value.name()).verdict, Verdict::Fail);
        assert!(b1.to_string().starts_with("value - today: PASS"), "{b1}");
    }

    /// The readout's units are `diff`'s: an unreproducible delivery and one on a channel below the anchor
    /// count nowhere; each store is its own stratum (the same session name in two stores is two
    /// sessions); and it is NOT RUN without either arm, the scale a clause reads, a judged channel or
    /// labelled deliveries.
    #[test]
    fn the_readout_counts_diffs_units_per_store() {
        let row = |store: &str, session: &str, channel: Channel, class: Class, value_driver: bool, ok: bool, reached: [bool; 4]| RankingRow {
            store: store.into(),
            session: session.into(),
            check: "C".into(),
            lesson: "L".into(),
            channel,
            class,
            value_driver,
            ok,
            reached: reached.to_vec(),
        };
        // Reached per (value at 1, value at 0.5, today at 1, today at 0.5).
        let score = RankingScore {
            arms: vec!["value".into(), "today".into()],
            scales: vec![1.0, 0.5],
            judged: vec![Channel::Live],
            fidelity: Some(1.0),
            rows: vec![
                row("s1", "x", Channel::Live, Class::Up, true, true, [true, true, true, false]),
                row("s2", "x", Channel::Live, Class::Up, false, true, [true, false, true, true]),
                row("s1", "y", Channel::Live, Class::Up, true, false, [false; 4]),
                row("s1", "x", Channel::Early, Class::Up, true, true, [true, true, false, false]),
                row("s2", "x", Channel::Live, Class::Never, false, true, [false, false, true, true]),
            ],
            ..RankingScore::default()
        };
        let r = score.decide("value", "today");
        assert_eq!(r.verdict, Verdict::Pass, "{}", r.why);
        let p = r.primary.as_ref().unwrap();
        assert_eq!((p.n, p.sessions, p.mean, p.lo), (1, 1, 1.0, 1.0));
        let n = r.non_inferior.as_ref().unwrap();
        assert_eq!((n.n, n.sessions, n.mean, n.lo, n.hi), (2, 2, 0.0, 0.0, 0.0), "one session per store: every resample sums +1 and -1");
        let never = r.levels[1].never.as_ref().unwrap();
        assert_eq!((never.n, never.mean), (1, -1.0));
        let not_run = |s: &RankingScore, b: &str, a: &str| s.decide(b, a).verdict;
        assert_eq!(not_run(&score, "value", "nope"), Verdict::NotRun);
        assert_eq!(not_run(&score, "nope", "today"), Verdict::NotRun);
        let only_one = RankingScore { scales: vec![1.0, 0.75], ..score.clone() };
        assert_eq!(not_run(&only_one, "value", "today"), Verdict::NotRun);
        assert_eq!(not_run(&RankingScore { judged: Vec::new(), ..score.clone() }, "value", "today"), Verdict::NotRun);
        assert_eq!(not_run(&RankingScore { fidelity: None, ..score.clone() }, "value", "today"), Verdict::NotRun);
        let no_driver = RankingScore { rows: score.rows.iter().map(|r| RankingRow { value_driver: false, ..r.clone() }).collect(), ..score.clone() };
        let nd = no_driver.decide("value", "today");
        assert_eq!((nd.verdict, nd.primary.is_none(), nd.non_inferior.is_some()), (Verdict::NotRun, true, true), "{}", nd.why);
    }

    // ---- Slice I2: the learned arm ----

    /// `f` over the store `d`'s world, as each check of a pass reads it.
    fn with_world(d: &Path, f: impl FnOnce(&World, &HashMap<&str, PoolRow>)) {
        let pools_text = read_or_empty(&crate::pools::path(d)).unwrap();
        let rows = rows(&pools_text);
        let (local, team) = outcome::team_parts(&d.join("lessons.jsonl"), outcome::on());
        let none = HashMap::new();
        let store = Store { name: "", home: d, rewrites: &none, cutoff_ms: 0 };
        let world = World::new(&store, &rows, &local, team).unwrap();
        f(&world, &rows);
    }

    /// A key that is the score times `sign`, recording the features `features` gives each lesson it keys.
    struct ScoreKey {
        sign: f64,
        seen: std::cell::RefCell<Vec<(String, Features)>>,
    }

    impl ScoreKey {
        fn new(sign: f64) -> ScoreKey {
            ScoreKey { sign, seen: std::cell::RefCell::new(Vec::new()) }
        }
    }

    impl RankKey for ScoreKey {
        fn key(&self, at: CheckAt, score: f64, c: &Challenge, tokens: usize) -> f64 {
            self.seen.borrow_mut().push((c.id.clone(), features(at, score, c, tokens)));
            self.sign * score
        }
    }

    /// The override path: a key equal to the score shows what the score shows, at a pool check at every
    /// budget and at an early check at every cap; a key that reverses it moves the pool's fill.
    #[test]
    fn a_key_equal_to_the_score_shows_what_the_score_shows() {
        let d = pressure("rank-key-pool");
        with_world(&d, |world, rows| {
            let f = SessionFiles::read(&d.join("state"), S).unwrap().unwrap();
            let mut p = pool_input(world, &rows["P1"], &f, S, "P1").unwrap();
            let ix = PoolIndex::new(&p.cs, &p);
            let (same, reversed) = (ScoreKey::new(1.0), ScoreKey::new(-1.0));
            let mut moved = false;
            for budget in 0..=3 * rows["P1"].budget {
                p.budget = budget;
                let today = pool_shown_keyed(&p.cs, &p, &ix, None);
                assert_eq!(pool_shown_in(&p.cs, &p, &ix), today, "None is pool_shown_in");
                assert_eq!(pool_shown_keyed(&p.cs, &p, &ix, Some(&same)), today, "budget {budget}");
                moved |= pool_shown_keyed(&p.cs, &p, &ix, Some(&reversed)) != today;
            }
            assert!(moved, "a reversed key moves the fill where the budget binds");
            assert!(!same.seen.borrow().is_empty());
        });
        let d = early_pressure("rank-key-early");
        with_world(&d, |world, _| {
            let f = SessionFiles::read(&d.join("state"), S).unwrap().unwrap();
            let (context, topics) = early_inputs(&f.ctx, "E1").unwrap();
            let (cs, _, _) = world.at_memory(S, &f.place, 50_000);
            let done = crate::hook::had_in(context);
            let ix = EarlyIndex::new(&cs, &conscience::work_text(context));
            let ranked = ix.ranked(&cs);
            let same = ScoreKey::new(1.0);
            for cap in 0..=conscience::EARLY_CAP + 1 {
                let today = early_delivered_capped(&cs, &ranked, &topics, &done, cap);
                assert_eq!(early_delivered_keyed(&cs, &ranked, &topics, &done, cap, Some(&same)), today, "cap {cap}");
            }
            assert!(same.seen.borrow().iter().all(|(_, f)| f.early == 1.0 && f.relative > 0.0 && f.relative <= 1.0));
        });
    }

    /// A test model: `intercept`, the coefficients of `coef` (feature name, weight; every other 0), the
    /// lesson effects, the impacts and the store mean.
    struct Spec<'a> {
        intercept: f64,
        coef: &'a [(&'a str, f64)],
        effect: &'a [(&'a str, f64)],
        impact: &'a [(&'a str, f64)],
        mean: f64,
    }

    /// P = σ(0) for every lesson, E its `impact`, else 1.
    fn impact_only<'a>(impact: &'a [(&'a str, f64)]) -> Spec<'a> {
        Spec { intercept: 0.0, coef: &[], effect: &[], impact, mean: 1.0 }
    }

    /// The model file of `m` fit before `fit`, as `rank-fit` writes one (report fields beside).
    fn model_file(d: &Path, name: &str, fit: i64, m: &Spec) -> PathBuf {
        let mut c: serde_json::Map<String, serde_json::Value> =
            ["ln_bm25", "relative", "vector", "activation", "belief", "early", "ln_tokens", "trust"].iter().map(|k| ((*k).to_string(), 0.0.into())).collect();
        for (k, w) in m.coef {
            c.insert((*k).to_string(), (*w).into());
        }
        let map = |kv: &[(&str, f64)]| kv.iter().map(|(k, v)| ((*k).to_string(), serde_json::Value::from(*v))).collect::<serde_json::Map<_, _>>();
        let v = serde_json::json!({
            "fit_before_ms": fit, "intercept": m.intercept, "coef": c, "lesson_effect": map(m.effect), "impact": map(m.impact),
            "store_mean": m.mean, "lesson_spread": 0.3, "note": "fit report fields are skipped"
        });
        let p = d.join(name);
        std::fs::write(&p, v.to_string()).unwrap();
        p
    }

    /// The model whose key is today's score times e^−60: P ≈ e^z far below 0, z = −60 + ln relevance +
    /// ln tokens + ln(weight × trust / NEUTRAL) (the lesson's effect: the weight and trust its check
    /// ranks with), so P / tokens ∝ relevance × weight × trust.
    fn todays_form(d: &Path, fit: i64, weight_trust: &[(&str, f64)]) -> LearnedModel {
        let effect: Vec<(&str, f64)> = weight_trust.iter().map(|(id, wt)| (*id, (wt / crate::trust::NEUTRAL).ln())).collect();
        let spec = Spec { intercept: -60.0, coef: &[("ln_bm25", 1.0), ("ln_tokens", 1.0)], effect: &effect, impact: &[], mean: 1.0 };
        read_model(&model_file(d, "todays-form.json", fit, &spec), fit).unwrap()
    }

    /// Arm L with a model that reduces to today's form reaches exactly what Today reaches, delivery by
    /// delivery at every scale, at a pool check (the row's logged weights) and at an early check (the
    /// derived weights and the session's draw).
    #[test]
    fn a_model_of_todays_form_reaches_as_today() {
        let d = pressure("rank-learned-today-pool");
        let ids: Vec<String> = conscience::load_unweighted(&d.join("lessons.jsonl"), None).into_iter().map(|c| c.id).collect();
        let wt: Vec<(&str, f64)> = ids.iter().map(String::as_str).zip(p1_weights().into_iter().map(|w| w * 0.5)).collect();
        let m = todays_form(&d, P1_WINDOW.from_ms, &wt);
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Learned(Box::new(m))], &SCALES).unwrap();
        assert_eq!(r.arms, ["today", LEARNED]);
        for row in &r.rows {
            assert_eq!(row.reached[0..3], row.reached[3..6], "{row:?}");
        }
        assert_ne!(reach_of(&r, "LX")[2], reach_of(&r, "LY")[2], "the budget binds at half");
        assert_eq!((r.totals[5].tokens_added, r.totals[5].tokens_dropped), (0, 0));
        let d = early_pressure("rank-learned-today-early");
        let memory = memory_at(&d, 50_000);
        let wt: Vec<(&str, f64)> = memory.iter().map(|(id, m)| (id.as_str(), m.weight(id, None) * crate::trust::NEUTRAL)).collect();
        let m = todays_form(&d, P1_WINDOW.from_ms, &wt);
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Learned(Box::new(m))], &[1.0, 0.5]).unwrap();
        assert_eq!(r.rows.len(), 6);
        for row in &r.rows {
            assert_eq!(row.reached[0..2], row.reached[2..4], "{row:?}");
        }
    }

    /// A lesson of high expected impact is reached first under pressure: at a pool check LY (E 4) takes
    /// the one slot half the budget has, where Today keeps the frequent LX; at an early check the lesson
    /// with E 100 takes one of the two slots Today gives others. At the logged budget nothing moves.
    #[test]
    fn a_high_impact_lesson_is_reached_first_at_half_the_budget() {
        let d = pressure("rank-learned-impact");
        let m = read_model(&model_file(&d, "m.json", P1_WINDOW.from_ms, &impact_only(&[("LY", 4.0)])), P1_WINDOW.from_ms).unwrap();
        assert_eq!((m.e("LY"), m.e("LX")), (4.0, 1.0), "an unscored lesson gets the store mean");
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Learned(Box::new(m))], &[1.0, 0.5]).unwrap();
        let (x, y) = (reach_of(&r, "LX"), reach_of(&r, "LY"));
        assert_eq!((x[1], y[1]), (true, false), "Today at half: LX");
        assert_eq!((x[3], y[3]), (false, true), "learned at half: LY");
        assert_eq!((x[0], y[0], x[2], y[2]), (true, true, true, true), "s = 1 shows both");
        let d = early_pressure("rank-learned-impact-early");
        let today = score_ranking(&d, P1_WINDOW, &[Ranking::Today], &[0.5]).unwrap();
        let mut out: Vec<&str> = today.rows.iter().filter(|row| !row.reached[0]).map(|row| row.lesson.as_str()).collect();
        out.sort_unstable();
        let high = out[0];
        let m = read_model(&model_file(&d, "m.json", P1_WINDOW.from_ms, &impact_only(&[(high, 100.0)])), P1_WINDOW.from_ms).unwrap();
        let r = score_ranking(&d, P1_WINDOW, &[Ranking::Today, Ranking::Learned(Box::new(m))], &[0.5]).unwrap();
        let shown: HashSet<&str> = r.rows.iter().filter(|row| row.reached[1]).map(|row| row.lesson.as_str()).collect();
        assert!(shown.contains(high) && shown.len() == 2, "{high} takes a slot: {shown:?}");
    }

    /// The key is P × E per token: with P flat (no coefficient on `ln_tokens`) one lesson's key at a
    /// line of 400 tokens is a quarter of its key at 100, and a lesson of E 3 keys three times an
    /// unscored one at the same cost. A key that drops the division or the impact fails here.
    #[test]
    fn the_key_is_expected_impact_per_token() {
        let d = tmp("rank-key-per-token");
        let m = read_model(&model_file(&d, "m.json", 1, &impact_only(&[("A", 3.0)])), 1).unwrap();
        let mut cs = conscience::load_unweighted(&pressure("rank-key-per-token-store").join("lessons.jsonl"), None);
        let (mut a, b) = (cs.remove(0), cs.remove(0));
        a.id = "A".into();
        let at = CheckAt { early: false, top: 2.0, vector: &[], q: None };
        let k = |c: &Challenge, tokens: usize| m.key(at, 1.0, c, tokens);
        assert!(k(&a, 100) > 0.0);
        assert!((k(&a, 100) / k(&a, 400) - 4.0).abs() < 1e-12, "per token");
        assert!((k(&a, 100) / k(&b, 100) - 3.0).abs() < 1e-12, "times E");
    }

    /// The model file: fit for another window, a missing or unknown feature, a number that is not
    /// finite or an impact not above 0 is refused; extra report fields are skipped.
    #[test]
    fn a_model_fit_for_another_window_or_malformed_is_refused() {
        let d = tmp("rank-model-file");
        let p = model_file(&d, "m.json", 40_000, &Spec { intercept: 0.5, coef: &[("trust", 2.0)], effect: &[("A", 0.25)], impact: &[("A", 2.0)], mean: 0.8 });
        let m = read_model(&p, 40_000).unwrap();
        assert_eq!((m.intercept, m.coef.trust, m.lesson_effect["A"], m.e("A"), m.e("B")), (0.5, 2.0, 0.25, 2.0, 0.8));
        assert!(matches!(read_model(&p, 39_999), Err(ModelError::Window { fit_before_ms: 40_000, from_ms: 39_999, .. })));
        assert!(matches!(read_model(&d.join("none.json"), 40_000), Err(ModelError::Io { .. })));
        let bad = |name: &str, edit: &dyn Fn(&mut serde_json::Value)| {
            let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            edit(&mut v);
            let q = d.join(name);
            std::fs::write(&q, v.to_string()).unwrap();
            read_model(&q, 40_000)
        };
        assert!(matches!(bad("unknown.json", &|v| v["coef"]["frequency"] = 1.0.into()), Err(ModelError::Parse { .. })));
        assert!(matches!(bad("missing.json", &|v| drop(v["coef"].as_object_mut().unwrap().remove("belief"))), Err(ModelError::Parse { .. })));
        assert!(matches!(bad("no-mean.json", &|v| drop(v.as_object_mut().unwrap().remove("store_mean"))), Err(ModelError::Parse { .. })));
        assert!(matches!(bad("zero.json", &|v| v["impact"]["A"] = 0.0.into()), Err(ModelError::Invalid { positive: true, .. })));
        assert!(matches!(bad("mean.json", &|v| v["store_mean"] = (-1.0).into()), Err(ModelError::Invalid { positive: true, .. })));
        assert!(matches!(bad("null.json", &|v| v["intercept"] = serde_json::Value::Null), Err(ModelError::Parse { .. })));
        // The key: P × E / tokens, P = σ(intercept + coef · features + the lesson's effect).
        let f = Features { ln_bm25: 0.0, relative: 1.0, vector: 0.0, activation: 0.0, belief: 0.5, early: 0.0, ln_tokens: 0.0, trust: 0.5 };
        assert!((m.p("A", &f) - sigmoid(0.5 + 1.0 + 0.25)).abs() < 1e-15);
        assert!((m.p("B", &f) - sigmoid(1.5)).abs() < 1e-15);
        assert!((sigmoid(-800.0) - 0.0).abs() < 1e-300 && sigmoid(800.0) == 1.0 && sigmoid(0.0) == 0.5);
    }

    /// `--model DIR=FILE` and `--features FILE` parse as `--ranking`'s options: a model names a store and
    /// is given for every store or none; neither runs without `--ranking`.
    #[test]
    fn model_and_features_options_parse_and_need_ranking() {
        let a = parse_args(&["--ranking", "--store", "a", "--model", "a=m.json", "--features", "f.jsonl"]).unwrap();
        assert_eq!((a.model.clone(), a.features), (vec![("a", "m.json")], Some("f.jsonl")));
        assert_eq!(check_consequence(&a), Ok(()));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--model", "a"]), Err(ArgsError::Model("a".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--model", "=m"]), Err(ArgsError::Model("=m".into())));
        assert_eq!(parse_args(&["--store", "a", "--model", "a=m"]), Err(ArgsError::NeedsRanking("--model".into())));
        assert_eq!(parse_args(&["--store", "a", "--features", "f"]), Err(ArgsError::NeedsRanking("--features".into())));
        assert_eq!(parse_args(&["--ranking", "--store", "a", "--features"]), Err(ArgsError::Missing("--features".into())));
        let two = parse_args(&["--ranking", "--store", "a", "--store", "b", "--model", "a=m"]).unwrap();
        assert_eq!(check_consequence(&two), Err(ArgsError::ModelMissing("b".into())));
        let stray = parse_args(&["--ranking", "--store", "a", "--model", "z=m"]).unwrap();
        assert_eq!(check_consequence(&stray), Err(ArgsError::ModelStore("z".into())));
        let both = parse_args(&["--ranking", "--store", "a", "--store", "b", "--model", "a=m", "--model", "b=n", "--consequence", "a=c"]).unwrap();
        assert_eq!(check_consequence(&both), Err(ArgsError::ConsequenceMissing("b".into())));
    }

    /// The feature dump: one row per labelled delivery before the window's end, the window's start on
    /// each, its label, and where its check ranked it the features the learned key reads there.
    #[test]
    fn the_feature_dump_gives_the_features_the_key_reads() {
        let d = pressure("rank-features");
        let rows = score_features(&d, P1_WINDOW).unwrap();
        assert_eq!(rows.len(), 2);
        let key = ScoreKey::new(1.0);
        with_world(&d, |world, pools| {
            let f = SessionFiles::read(&d.join("state"), S).unwrap().unwrap();
            let p = pool_input(world, &pools["P1"], &f, S, "P1").unwrap();
            let ix = PoolIndex::new(&p.cs, &p);
            pool_shown_keyed(&p.cs, &p, &ix, Some(&key));
        });
        for r in &rows {
            assert_eq!((r.label, r.channel, r.ok, r.window_from_ms, r.ms), (Label::Changed, Channel::Live, true, P1_WINDOW.from_ms, 50_200), "{r:?}");
            let seen = key.seen.borrow().iter().find(|(id, _)| *id == r.lesson).map(|(_, f)| *f);
            assert_eq!(r.features, seen, "{}: the dump's features are the key's", r.lesson);
        }
        let x = rows.iter().find(|r| r.lesson == "LX").and_then(|r| r.features).unwrap();
        let y = rows.iter().find(|r| r.lesson == "LY").and_then(|r| r.features).unwrap();
        assert_eq!((x.relative, x.early, x.vector, x.trust), (1.0, 0.0, 0.0, 0.5));
        assert!((y.relative - 0.6 / 1.5).abs() < 1e-12, "LY's score over LX's: the same match at weight 0.6 against 1.5");
        assert!((x.ln_bm25 - y.ln_bm25).abs() < 1e-12, "the same match: weight and trust are divided out");
        let memory = memory_at_p1(&d);
        assert_eq!((x.activation, x.belief), (memory["LX"].activation, memory["LX"].mean()));
        // Early: the check's rows, all before a window that starts after it (the fit's).
        let d = early_pressure("rank-features-early");
        let later = Window { from_ms: 60_000, to_ms: 70_000 };
        let rows = score_features(&d, later).unwrap();
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|r| r.ms < r.window_from_ms && r.window_from_ms == 60_000 && r.channel == Channel::Early));
        assert!(rows.iter().filter_map(|r| r.features).all(|f| f.early == 1.0 && f.relative > 0.0 && f.relative <= 1.0));
        assert!(rows.iter().all(|r| r.features.is_some()), "every delivered lesson ranked on topic");
        assert!(score_features(&d, Window { from_ms: 0, to_ms: 50_000 }).unwrap().is_empty(), "nothing before the window's end");
    }

    /// `--ranking --model --features` end to end: the learned arm joins the arms of every store, its
    /// levels are printed without a verdict, the dump has one JSON line per labelled delivery; a model
    /// fit for another window or a dump it cannot write exits 1.
    #[test]
    fn ranking_main_runs_the_learned_arm_and_dumps_features() {
        let d = pressure("rank-main-learned");
        let (out, feats) = (d.join("ranking.json"), d.join("features.jsonl"));
        let before = (40_000 + RANKING_DAYS * 86_400_000).to_string();
        let (dir, path, fpath) = (d.to_string_lossy().into_owned(), out.to_string_lossy().into_owned(), feats.to_string_lossy().into_owned());
        let model = |name: &str, fit: i64| format!("{dir}={}", model_file(&d, name, fit, &impact_only(&[("LY", 4.0)])).to_string_lossy());
        let good = model("m.json", 40_000);
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--model", &good, "--features", &fpath, "--out", &path]), 0);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(v["arms"], serde_json::json!(["today", "today_derived", "value", "learned"]));
        assert!(v.get("learned").is_none(), "no verdict under Slice I1's bars for L");
        let lines: Vec<serde_json::Value> = std::fs::read_to_string(&feats).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines.iter().all(|l| l["label"] == "changed" && l["window_from_ms"] == 40_000 && l["features"].as_object().is_some_and(|f| f.len() == 8)),
            "{lines:?}"
        );
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--model", &model("late.json", 40_001), "--out", &path]), 1);
        let unwritable = d.join("missing-dir").join("f.jsonl");
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--features", &unwritable.to_string_lossy(), "--out", &path]), 1);
    }

    /// `borg debug wording --ranking` end to end: the JSON written to `--out` holds the readouts beside
    /// the rows, B2's with a consequence map fit for the window; exit 2 for a usage error, 1 for a store
    /// without outcomes, a map fit for another window or an `--out` it cannot write.
    #[test]
    fn ranking_main_writes_the_readouts_and_exits_by_kind() {
        let d = pressure("rank-main");
        let out = d.join("ranking.json");
        // The window's start 40 000: the history before it, P1 inside.
        let before = (40_000 + RANKING_DAYS * 86_400_000).to_string();
        let (dir, path) = (d.to_string_lossy().into_owned(), out.to_string_lossy().into_owned());
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--budget-scale", "1,0.5", "--out", &path]), 0);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(v["decision"]["verdict"], "PASS", "{v}");
        assert_eq!((v["decision"]["b"].as_str(), v["decision"]["a"].as_str()), (Some("value"), Some("today")));
        assert_eq!(v["derived"]["b"], "today_derived");
        assert!(v["consequence"].is_null());
        assert_eq!(v["arms"], serde_json::json!(["today", "today_derived", "value"]));
        assert_eq!(v["rows"].as_array().map(Vec::len), Some(2));
        assert_eq!(main(&["--ranking"]), 2);
        assert_eq!(main(&["--ranking", "--store", &dir, "--consequence", "elsewhere=c.json"]), 2);
        let empty = tmp("rank-main-empty");
        assert_eq!(main(&["--ranking", "--store", &empty.to_string_lossy()]), 1);
        // A consequence map fit up to the window's start runs B2; one fit up to another instant (here the
        // window's end, so it read the window's checks), or a run whose window another --before moves, is
        // refused.
        let map = |name: &str, fit: i64| {
            let p = d.join(name);
            std::fs::write(&p, format!(r#"{{"fit_before_ms": {fit}, "c": {{"LY": 2}}}}"#)).unwrap();
            format!("{dir}={}", p.to_string_lossy())
        };
        let (fit, late) = (map("c.json", 40_000), map("late.json", 40_000 + RANKING_DAYS * 86_400_000));
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--consequence", &fit, "--out", &path]), 0);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!((v["consequence"]["b"].as_str(), v["consequence"]["a"].as_str()), (Some("value_consequence"), Some("value")), "{v}");
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--consequence", &late, "--out", &path]), 1);
        assert_eq!(main(&["--ranking", "--store", &dir, "--consequence", &fit, "--out", &path]), 1, "without --before the window ends after the last outcome");
        let unwritable = d.join("missing-dir").join("ranking.json");
        assert_eq!(main(&["--ranking", "--store", &dir, "--before", &before, "--out", &unwritable.to_string_lossy()]), 1);
    }
}
