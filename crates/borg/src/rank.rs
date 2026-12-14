//! The learned ranking (Slice R1): per store, the order a check fills its pool in, learned from that
//! store's own outcomes and anchored on today's order (conscience.rs `rank_raw_in`: score = relevance ×
//! weight × trust / `trust::NEUTRAL`).
//!
//! **The model.** P(the work changes | shown) = σ(β₀ + Σₖ βₖ·(xₖ − cₖ) + u_lesson), x the eight
//! `features` (`NAMES`), c their weighted means over the training rows (`RankModel::center`), u the
//! lesson's effect (one random-effect family, its spread learned by EM). The prior of βₖ is
//! N(`MEANS`ₖ, `PRIOR_SD`²), its sd fixed: mean 1 on `ln_bm25`, `ln_w`, `ln_trust` and `ln_tokens`,
//! whose sum is ln(score) + ln(tokens) (`features`), mean 0 on `relative`, `vector`, `act` and `q`.
//! It takes from the importance report's Slice I3 its fixed prior sd and its one lesson family, not its
//! estimator: I3's learned key was P / tokens, unanchored, with every prior (the intercept's too) at
//! N(0, 2.5²), no lesson weight among its features, trust linear and no forgetting or negative sampling.
//! So I3's +0.30 changes per check out of sample is not this model's value; this model's own is what
//! `borg debug ope --store DIR --fit-before MS` measures (rank_ope.rs), and the live monitor below.
//!
//! **Used, and reverted by its measured value.** A store's fit is its learned order wherever it has a
//! change and a non-change label to fit on and the fit converged (`fit_rows`); the prior (today's
//! order) only without them or when the fit fails. The burden is on the evidence against it: every
//! refit (`refit`) values the learned orders that filled the store's pools against today's on the same
//! random draws (rank_ope.rs `monitor`: logged − today over the checks a learned order filled in the
//! newest `FIT_SESSIONS` sessions, and only those, 95% session bootstrap), and where that is measurably
//! worse (its upper bound below 0, from at least `REVERT_SESSIONS` sessions whose difference is not 0)
//! the model is `reverted`: the hooks fill in today's order (`RankModel::in_use`). **The revert's rule,
//! stated once here:** it holds while the learned-filled checks still in the newest `FIT_SESSIONS`
//! sessions revert (`reverts`), and lifts at the first refit where they do not. Nothing times it out
//! and nothing a reverted store does moves it: its pools fill in today's order, which the monitor does
//! not read, so the interval changes only as learned-filled sessions age out of that window. With fewer
//! left it widens, and it can lift while some worse sessions remain (fewer than `REVERT_SESSIONS`, or an
//! interval that reaches 0 again); once none is left there is nothing against the learned order. That
//! refit's model (fit on the newer sessions) then fills the pools again: a retry without a timer.
//!
//! **The key** is the odds of a change per token, e^(η − ln tokens). With every coefficient at its
//! prior mean it is e^(β₀ − Σ meanₖ·cₖ + u) × score: without lesson effects today's score order
//! exactly. The live order reads it as its departure from that (`RankModel::ratio`, `anchored`). Why
//! odds, not P / tokens: under the logistic link P / tokens = 1 / (tokens +
//! e^−(η − ln tokens)) at the prior means, which orders by tokens wherever P is not small; the odds are
//! P / (1 − P), within 11% of P for P ≤ 0.1, and keep the anchor exact at any intercept.
//!
//! **The order a pool fills in** (`anchored`) is anchored on today's fill, not on the score alone:
//! today's fill (whole.rs `select_filled`) hoists its shortlist head (BM25's top 30, then the vector
//! hits) ahead of the rest of the ranking, and the vector hits there sit above lessons that score more.
//! Each lesson's anchor (`anchors`) is its score where today's order ranks by it, and for a hoisted
//! lesson a value between its neighbours' anchors, so the anchors never increase along today's fill
//! order. The learned order sorts by the key of each lesson as if it scored its anchor
//! (`RankModel::anchored`): anchor × the model's departure from its prior taken at the anchor
//! (`RankModel::ratio`, e^(u + Σ (βₖ − meanₖ)(xₖ − cₖ))), ties in today's order. Where today's order
//! ranks by the score that is the key itself; a hoisted lesson stands on the key's scale at its anchor,
//! so a model whose key rises with the score alone (any common slope on the score's ln terms) keeps it
//! between its neighbours, and only its other features (tokens, vector, act, q) and its effect u move
//! it past one. At the prior every ratio is 1 exactly, so the order is today's fill, byte for byte, and
//! a model a hair off its prior moves nothing.
//!
//! **Training rows** (`rows`): the shown members (role ≠ 0, π > 0) of the pool checks (pools.rs) of
//! the newest `FIT_SESSIONS` sessions, not failed, with today's score above 0 (the logged relevance the
//! score used, `rel`, else the word match `bm25q` before R1) and known tokens, labelled 1
//! when their final verdict at (session, check, lesson) is a change (placebos never; wording_replay.rs
//! `finals`'s rule, `Label::yields_to`). Each weighs 1/π, normalised to mean 1, and the label fades with
//! its age (glmm.rs `decay`, the half-life chosen by prequential likelihood, `half_life`), so a store
//! that shifts after a batch import or a move picks a short half-life by itself. Time is the row's own
//! check, not its session's start (`Log::slice`): a row's tick is the newest session started at or
//! before its check, so the age counts the sessions begun since the check ran, and the half-life's
//! prequential choice predicts each slice (the checks from one session's start to the next's) from the
//! rows of checks before it only. A session that runs for days thus never lends its later checks, or
//! their verdicts, to the prediction of a session that began before them. Every positive
//! is kept and the negatives are sampled by a hash of (session, check, lesson) at a rate weighted back
//! (`NEG_TARGET`): unbiased for the logistic model, and it bounds the fit's time.
//!
//! **Where it runs.** `fit` and `refresh` run detached (`borg learn` at a session end), never in a hook;
//! a hook only `load`s `rank-model.json`, local beside the store like `select-summary.json`, never
//! synced. A missing or unusable file means no model: today's path. A lesson the fit has not seen (new,
//! imported or moved in) ranks on its features at u = 0 with or without a refit; an import or a move
//! changes neither file the fit reads, so the ranking follows a changed store as new sessions' verdicts
//! arrive, at the half-life the prequential choice picks.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::conscience::Challenge;
use crate::glmm::{self, Coef, Est, Obs, PRIOR_SD};
use crate::jsonl::Text;
use crate::trust::NEUTRAL;

/// Protocol: the version of `rank-model.json`'s layout (`RankModel::v`); a file of another is not read.
pub const VERSION: u32 = 1;

/// The model's file in a store's directory.
pub const FILE: &str = "rank-model.json";

/// The features, in `Features`' order. Protocol: the layout of `RankModel::coef`, `sd` and `center` (a
/// file of another layout is refused by its `VERSION`).
pub const K: usize = 8;
/// Their names, in `Features`' order, for `borg status` and `borg debug`. Protocol: append only. An
/// early `asked` record logs its features by position (outcome.rs `features`, a list of any length), so
/// a new feature goes at the end and none is reordered or removed
/// (`the_feature_names_only_grow_at_their_end`).
pub const NAMES: [&str; K] = ["ln_bm25", "ln_w", "ln_trust", "ln_tokens", "relative", "vector", "act", "q"];
pub(crate) const LN_BM25: usize = 0;
pub(crate) const LN_W: usize = 1;
pub(crate) const LN_TRUST: usize = 2;
pub(crate) const LN_TOKENS: usize = 3;
pub(crate) const RELATIVE: usize = 4;
pub(crate) const VECTOR: usize = 5;
pub(crate) const ACT: usize = 6;
pub(crate) const Q: usize = 7;
/// The prior means (module doc). Method: 1 on the four ln terms makes P ∝ score × tokens, so the key
/// at the prior is today's score; 0 on the rest adds nothing to it.
pub const MEANS: [f64; K] = [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0];

/// The design's width: the intercept, then the features.
const D: usize = K + 1;
/// The random-effect families: one, the lesson.
const F: usize = 1;

/// Negatives a fit keeps at most in expectation: the rate of the hash sample is
/// min(1, `NEG_TARGET` / negatives), each kept one weighted 1/rate. Guard: bounds the fit's time, about
/// linear in the rows (O(rows·K²) per Newton step, a few hundred steps over EM and the half-life
/// grid). Sized by `fit_benchmark` on a copy of the biggest store, re-run on the fit as shipped (no
/// held-out gate, no ARD; 2026-12-10: 44,842 shown rows, 485 positives; one core, test profile, the
/// process's CPU time of the fit alone, getrusage, two runs each: 5.92–5.94 s with every row,
/// 2.68–2.69 s at 20,000, 1.23 s at 10,000, 1.02–1.03 s at 8,000, every fit converged; the read
/// 0.2 s): 10,000 keeps about 20 negatives per positive there, where a case-control sample
/// already has over 95% of the full sample's efficiency for the slopes (1 − 1/(c + 1), c controls per
/// case).
pub const NEG_TARGET: usize = 10_000;

/// A logged or live lesson's features (`NAMES`).
pub type Features = [f64; K];

/// What `features` reads of a lesson at a check, from the live pool (`Member::of`) or from its pool
/// log row (`logged`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Member {
    /// Today's score (conscience.rs `rank_raw_in`, after scope, dormant recall and successors; `score_of`
    /// of its logged relevance for a logged row).
    pub score: f64,
    /// The memory weight and the authors' trust the score was computed with.
    pub w: f64,
    pub trust: f64,
    /// The activation behind the weight (memory.rs `Memory::activation`).
    pub act: f64,
    /// The online value from earlier verdicts (pools.rs `q`), 0 without one.
    pub q: f64,
    /// A vector hit at the check (pools.rs `VECTOR`).
    pub vector: bool,
    /// Its line's tokens (whole.rs `cost`); 0 when unknown.
    pub tokens: usize,
}

impl Member {
    /// Lesson `c` ranked at `score` at the check `at`, its line costing `tokens`: its weight, trust and
    /// activation as it ranked, its q and vector flag from `at`. O(vector hits).
    #[must_use]
    pub fn of(at: &CheckAt, score: f64, c: &Challenge, tokens: usize) -> Member {
        Member {
            score,
            w: c.weight,
            trust: c.trust,
            act: c.activation,
            q: at.q.and_then(|q| q.get(&c.id)).copied().unwrap_or(0.0),
            vector: at.vector.contains(&c.id),
            tokens,
        }
    }
}

/// Today's score from its parts, as conscience.rs `rank_raw_in` computes it (same operations, same
/// order): a logged row's from its relevance (pools.rs `rel`, else `bm25q`), `w` and `trust`.
#[must_use]
pub fn score_of(relevance: f64, w: f64, trust: f64) -> f64 {
    relevance * w * trust / NEUTRAL
}

/// The features of `m` at a check whose best score is `top` (the relative score's base), whatever
/// their values: a score of 0 gives non-finite ln terms (`features` refuses them). The one place they
/// are computed: the live key, the training rows and the replay's arms (wording_replay.rs `features`)
/// all read them from here.
/// - `ln_bm25`: ln of the relevance, score × `NEUTRAL` / (w × trust);
/// - `ln_w`, `ln_trust`: ln w, ln(trust / `NEUTRAL`), so the four ln terms sum to ln(score) +
///   ln(tokens);
/// - `ln_tokens`: ln max(tokens, 1);
/// - `relative`: score / top, 0 when top is not above 0; `vector`: 1 for a vector hit; `act`, `q`.
///
/// O(1).
#[must_use]
pub fn raw_features(m: &Member, top: f64) -> Features {
    let mut x = [0.0; K];
    x[LN_BM25] = (m.score * NEUTRAL / (m.w * m.trust)).ln();
    x[LN_W] = m.w.ln();
    x[LN_TRUST] = (m.trust / NEUTRAL).ln();
    x[LN_TOKENS] = (m.tokens.max(1) as f64).ln();
    x[RELATIVE] = if top > 0.0 { m.score / top } else { 0.0 };
    x[VECTOR] = f64::from(u8::from(m.vector));
    x[ACT] = m.act;
    x[Q] = m.q;
    x
}

/// `raw_features` of a lesson today's order ranks (score above 0), None for any other or where a
/// feature is not finite: it teaches the key nothing (`rows` leaves it out; the order takes a hoisted
/// one's key at its anchor, `RankModel::anchored`). O(1).
#[must_use]
pub fn features(m: &Member, top: f64) -> Option<Features> {
    if m.score.is_nan() || m.score <= 0.0 {
        return None;
    }
    let x = raw_features(m, top);
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// What a check gives each ranked lesson's features beside the lesson: an early check or a pool check,
/// its best score (the relative score's base: at a pool check the best score among its eligible
/// lessons, which the log's `top` is too), the vector hits and the online values (pools.rs `q`; None:
/// every q 0).
#[derive(Debug, Clone, Copy)]
pub struct CheckAt<'v> {
    pub early: bool,
    pub top: f64,
    pub vector: &'v [String],
    pub q: Option<&'v HashMap<String, f64>>,
}

/// An order of the ranked lessons in place of their score.
pub trait RankKey {
    /// The key of lesson `c`, ranked at `score` at the check `at`, its line costing `tokens`; higher
    /// first.
    fn key(&self, at: CheckAt, score: f64, c: &Challenge, tokens: usize) -> f64;
}

/// `ranked` (best first, as `conscience::rank_raw_in` sorts it) by `key` in place of the score, ties by
/// the score, then `rank_raw_in`'s tie rule (the newer lesson first): the same lessons, so the
/// relevance gates read the same set; each pair holds its key, not its score. A key that never
/// decreases with the score keeps today's order exactly. O(L log L).
pub fn rekey<'c>(ranked: Vec<(f64, &'c Challenge)>, key: &dyn RankKey, at: CheckAt, cost: impl Fn(&Challenge) -> usize) -> Vec<(f64, &'c Challenge)> {
    let mut v: Vec<(f64, f64, &Challenge)> = ranked.into_iter().map(|(s, c)| (key.key(at, s, c, cost(c)), s, c)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)).then(b.2.origin_ms.cmp(&a.2.origin_ms)));
    v.into_iter().map(|(k, _, c)| (k, c)).collect()
}

/// Each lesson's anchor in today's fill order (`anchored`): `scores` holds each lesson's today score in
/// that order (0 for a lesson today does not rank). A lesson no later one outscores keeps its score; a
/// lesson today's order hoists above higher-scoring ones (a run of them before the lesson whose score
/// lifts them, the running maximum from the order's end) spreads evenly between the anchor before the
/// run and that score, so the anchors never increase along today's order and the hoisted ones keep a
/// margin to both neighbours. Method: the even spread is the least assumption about where between its
/// neighbours a hoisted lesson stands; only a run with no lesson before it, or whose neighbours tie,
/// ties. O(n).
#[must_use]
pub fn anchors(scores: &[f64]) -> Vec<f64> {
    let n = scores.len();
    let mut lift = vec![0.0; n];
    let mut most = 0.0f64;
    for i in (0..n).rev() {
        most = most.max(scores[i]);
        lift[i] = most;
    }
    let mut anchor = lift.clone();
    let mut i = 0;
    while i < n {
        if scores[i] >= lift[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && scores[j] < lift[j] && lift[j] == lift[i] {
            j += 1;
        }
        let before = if i > 0 { anchor[i - 1] } else { lift[i] };
        let m = (j - i) as f64;
        for (k, a) in anchor[i..j].iter_mut().enumerate() {
            *a = lift[i] + (before - lift[i]) * (m - k as f64) / (m + 1.0);
        }
        i = j;
    }
    anchor
}

/// The order a learned model fills a pool in (module doc): the places of today's fill order sorted by
/// `anchors` of `scores` × `ratio_at(place, anchor)`, higher first, ties in today's order, each with its
/// key. `ratio_at` gives the model's departure from its prior for the lesson at that place as if it
/// scored its anchor (`RankModel::anchored`), so anchor × ratio is, up to one constant for the check, the
/// learned key of a lesson scoring its anchor: the sort is by the key on one scale, hoisted lessons
/// included. Ratios all 1 give today's order exactly, and ratios within a lesson's margin to its
/// neighbours keep it. O(n log n).
#[must_use]
pub fn anchored(scores: &[f64], ratio_at: impl Fn(usize, f64) -> f64) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = anchors(scores).into_iter().enumerate().map(|(i, a)| (i, a * ratio_at(i, a))).collect();
    // Stable: ties keep today's order.
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// A store's learned ranking (module doc), as `rank-model.json` holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankModel {
    /// `VERSION`.
    pub v: u32,
    /// β₀ at the centred features, the coefficients βₖ (`NAMES`' order), their posterior sds, and the
    /// centre cₖ (the training rows' weighted feature means). A file written before held the gate's
    /// `ard` and `preq` too: they are not read.
    pub intercept: f64,
    pub coef: [f64; K],
    pub sd: [f64; K],
    pub center: [f64; K],
    /// Each trained lesson's effect u (0 for any other); their spread.
    pub lessons: BTreeMap<String, f64>,
    pub spread: f64,
    /// The forgetting's half-life in sessions (None: none).
    pub half_life: Option<u32>,
    /// What it was fit on: sessions read, shown members with a score and tokens, the rows kept (every
    /// positive and the sampled negatives), the positives, the negatives' sample rate, Kish's effective
    /// sample size of the aged weights.
    pub sessions: u32,
    pub shown: u32,
    pub rows: u32,
    pub positives: u32,
    pub neg_rate: f64,
    pub ess: f64,
    /// Shown members left out of the fit for want of their tokens (`Log::untokened`: a line before R1
    /// naming a wording the store no longer holds).
    #[serde(default)]
    pub untokened: u32,
    /// The newest check the fit read (epoch ms; 0 without one): a check after it is out of its sample
    /// (rank_ope.rs values a stored model only there).
    #[serde(default)]
    pub trained_ms: i64,
    /// The value of the orders that filled the store's pools against today's, as the refit measured it
    /// (rank_ope.rs `monitor`); None before a learned order filled a pool the fit read.
    #[serde(default)]
    pub value: Option<Monitor>,
    /// That value is measurably worse than today's (`reverts`): the hooks fill in today's order
    /// (`in_use`) while that evidence stays in the newest `FIT_SESSIONS` sessions (the module doc's rule).
    #[serde(default)]
    pub reverted: bool,
    /// Newton converged; the fit's wall time; when it was written (epoch ms).
    pub converged: bool,
    pub fit_ms: u64,
    pub at_ms: i64,
    /// `content_hash`: what the key depends on, so the pool log names the order that filled a pool.
    pub hash: String,
}

impl RankModel {
    /// The model at its prior: every coefficient at its mean, no lesson effect, so its order is today's
    /// (`ratio` 1 for every lesson). What a store without evidence holds.
    #[must_use]
    pub fn prior() -> RankModel {
        let mut m = RankModel {
            v: VERSION,
            intercept: 0.0,
            coef: MEANS,
            sd: [PRIOR_SD; K],
            center: [0.0; K],
            lessons: BTreeMap::new(),
            spread: glmm::LEVEL_START,
            half_life: None,
            sessions: 0,
            shown: 0,
            rows: 0,
            positives: 0,
            neg_rate: 1.0,
            ess: 0.0,
            untokened: 0,
            trained_ms: 0,
            value: None,
            reverted: false,
            converged: true,
            fit_ms: 0,
            at_ms: 0,
            hash: String::new(),
        };
        m.hash = m.content_hash();
        m
    }

    /// Whether the key is today's order: every coefficient at its prior mean and no lesson effect.
    #[must_use]
    pub fn is_prior(&self) -> bool {
        self.coef == MEANS && self.lessons.values().all(|u| *u == 0.0)
    }

    /// Why the hooks fill this store's pools in today's order, None where they fill them in this
    /// model's (`in_use`): at its prior, without a change and a non-change label (`Today::NoLabel`) or
    /// after a fit that failed (`Today::FitFailed`, `converged` false: `fit_rows` keeps no fit that did
    /// not converge, `or_prior`); else `Today::Reverted` once its measured value is worse (`reverted`).
    /// O(L).
    #[must_use]
    pub fn today_because(&self) -> Option<Today> {
        if self.is_prior() {
            return Some(if self.converged { Today::NoLabel } else { Today::FitFailed });
        }
        self.reverted.then_some(Today::Reverted)
    }

    /// Whether the hooks fill the store's pools in this model's order (hook.rs `pool`): learned and not
    /// reverted. The one predicate the hook, `borg status`, the web, the refit's stats event and `borg
    /// debug ope` read. O(L).
    #[must_use]
    pub fn in_use(&self) -> bool {
        self.today_because().is_none()
    }

    /// The coefficients off their prior mean (`MEANS`) by more than their posterior sd: how many features
    /// move the order from today's (`borg status`, the refit's stats event); 0 at the prior. Display:
    /// |z| > 1, one posterior sd; the key reads every coefficient as fit, moved or not. O(K).
    #[must_use]
    pub fn moved(&self) -> usize {
        (0..K).filter(|&k| (self.coef[k] - MEANS[k]).abs() > self.sd[k]).count()
    }

    /// The model's departure from its prior for `m` (lesson `lesson`) at a check whose best score is
    /// `top`: e^(u + Σ (βₖ − meanₖ)(xₖ − cₖ)), the key over the prior's key (`raw_features` of `m`);
    /// exactly 1 at the prior, and 1 for a score that is not above 0 (`anchored` gives it the anchor 0,
    /// behind every ranked lesson). A score above 0 whose weight or trust is not a positive finite number
    /// (a lesson `anchored` lifts to its anchor) reads its `ln_w` and `ln_trust` at the centre and
    /// `ln_bm25` as the rest of ln(score), so the three still sum to ln(score) (`raw_features`); any other
    /// feature that is not finite stands at the centre (no departure). O(K).
    #[must_use]
    pub fn ratio(&self, m: &Member, top: f64, lesson: &str) -> f64 {
        if m.score.is_nan() || m.score <= 0.0 {
            return 1.0;
        }
        let mut x = raw_features(m, top);
        if ![LN_BM25, LN_W, LN_TRUST].iter().all(|&k| x[k].is_finite()) {
            for k in [LN_W, LN_TRUST] {
                if !x[k].is_finite() {
                    x[k] = self.center[k];
                }
            }
            x[LN_BM25] = m.score.ln() - x[LN_W] - x[LN_TRUST];
        }
        for (v, c) in x.iter_mut().zip(&self.center) {
            if !v.is_finite() {
                *v = *c;
            }
        }
        let dev: f64 = (0..K).map(|k| (self.coef[k] - MEANS[k]) * (x[k] - self.center[k])).sum();
        (self.effect(lesson) + dev).exp()
    }

    /// The order this model fills a pool in (`anchored`): `today` holds each lesson of today's fill order
    /// (its `Member` at its today score, and its id), `top` the check's best score. Each lesson's ratio
    /// is taken at its anchor, not at its score: for a lesson today's fill hoists above higher-scoring
    /// ones (a vector hit past BM25's head) that is the key of a lesson scoring its anchor, so a model
    /// whose key rises with the score alone (any common slope on the score's ln terms, any centre and
    /// intercept) keeps today's fill exactly, hoisted lessons included, and only the rest of a lesson's
    /// features and its effect move it past a neighbour. Where today ranks by the score, anchor = score.
    /// O(n log n).
    #[must_use]
    pub fn anchored(&self, today: &[(Member, &str)], top: f64) -> Vec<(usize, f64)> {
        let scores: Vec<f64> = today.iter().map(|(m, _)| m.score).collect();
        anchored(&scores, |i, a| today.get(i).map_or(1.0, |(m, id)| self.ratio(&Member { score: a, ..*m }, top, id)))
    }

    /// Lesson `lesson`'s effect, 0 without one. O(log L).
    #[must_use]
    pub fn effect(&self, lesson: &str) -> f64 {
        self.lessons.get(lesson).copied().unwrap_or(0.0)
    }

    /// A blake3 hash (16 hex digits) of what the key depends on: the version, intercept, coefficients,
    /// centre and lesson effects. It names that content (the same content, the same hash), not the order:
    /// two models that differ only in what no order reads (the intercept, say) hash apart.
    #[must_use]
    pub fn content_hash(&self) -> String {
        let mut h = blake3::Hasher::new();
        h.update(b"borg-rank-model\0");
        h.update(&self.v.to_le_bytes());
        for x in std::iter::once(&self.intercept).chain(&self.coef).chain(&self.center) {
            h.update(&x.to_le_bytes());
        }
        for (id, u) in &self.lessons {
            h.update(id.as_bytes());
            h.update(b"\0");
            h.update(&u.to_le_bytes());
        }
        h.finalize().to_hex()[..16].to_string()
    }

    /// Every number finite, the version current and the hash its content's: what `read` checks.
    fn check(&self) -> Result<(), Unusable> {
        if self.v != VERSION {
            return Err(Unusable::Version { found: self.v });
        }
        let numbers = std::iter::once(&self.intercept)
            .chain(&self.coef)
            .chain(&self.sd)
            .chain(&self.center)
            .chain([&self.spread, &self.neg_rate, &self.ess])
            .chain(self.value.iter().flat_map(|v| [&v.mean, &v.lo, &v.hi]));
        if !numbers.copied().all(f64::is_finite) {
            return Err(Unusable::NotFinite);
        }
        if let Some(id) = self.lessons.iter().find(|(_, u)| !u.is_finite()).map(|(id, _)| id) {
            return Err(Unusable::EffectNotFinite { id: id.clone() });
        }
        if self.hash != self.content_hash() {
            return Err(Unusable::Hash);
        }
        Ok(())
    }
}

/// The value of the learned orders that filled a store's pools against today's (rank_ope.rs
/// `monitor`): logged − today in changes per check with its 95% session-bootstrap interval, over the
/// checks a learned order filled among those the refit read (the first at `since_ms`), how many checks
/// and sessions, and of the sessions those whose difference is not 0 (`differed`, `REVERT_SESSIONS`; 0
/// in a file from before it, which reverts nothing).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub since_ms: i64,
    pub checks: u32,
    pub sessions: u32,
    #[serde(default)]
    pub differed: u32,
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
}

/// Why a store with a model fills its pools in today's order (`RankModel::today_because`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Today {
    /// No change and non-change label to fit on: the prior.
    NoLabel,
    /// The fit failed (a singular system, a number that is not finite, Newton short of its optimum;
    /// `fit_rows`, `or_prior`): the prior.
    FitFailed,
    /// The orders a learned model filled measured worse than today's (`RankModel::reverted`).
    Reverted,
}

/// Sessions with a nonzero difference the monitor needs before its interval can revert a store
/// (`reverts`). Method: a session bootstrap's interval is only as wide as its resamples can vary. With
/// one session every resample is that session, so its interval has width 0 and one unlucky draw (one
/// changed lesson at a small chance, −1/π) would revert the store. A resample misses all of k sessions
/// that differ with chance about e^−k, so the 97.5th percentile can reach 0 only while e^−k > 2.5%; from
/// k = ⌈ln 40⌉ = 4 the interval resolves its upper tail whatever the sessions that measured 0, and
/// below that whether it reverts would depend on how many sessions measured nothing.
pub const REVERT_SESSIONS: u32 = 4;

/// Whether the measured value `v` of the learned orders reverts a store to today's (module doc): its
/// 95% interval lies below 0, so the learned orders that filled the store's pools measurably lost
/// changes against today's on the same draws, from at least `REVERT_SESSIONS` sessions whose difference
/// is not 0. Method: the monitor's own interval, no further margin; None (no learned order filled a
/// pool the refit read) reverts nothing. O(1).
#[must_use]
pub fn reverts(v: Option<&Monitor>) -> bool {
    v.is_some_and(|v| v.differed >= REVERT_SESSIONS && v.hi < 0.0)
}

/// Why a model file parses but cannot be used (`RankModel::check`).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Unusable {
    /// Another layout (`VERSION`).
    #[error("version {found} (this binary reads {VERSION})")]
    Version { found: u32 },
    /// A coefficient, sd, centre or statistic is not a finite number.
    #[error("a number is not finite")]
    NotFinite,
    /// A lesson's effect is not a finite number.
    #[error("the effect of lesson {id} is not finite")]
    EffectNotFinite { id: String },
    /// The hash is not its content's (`content_hash`): edited by hand or torn.
    #[error("its hash is not its content's")]
    Hash,
}

/// Why a store's ranking cannot be read, fit or written.
#[derive(Debug, thiserror::Error)]
pub enum RankError {
    /// A file cannot be read or written.
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The model file is no model object.
    #[error("{}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// The model file parses but cannot be used (`RankModel::check`).
    #[error("{}: {why}", path.display())]
    Invalid {
        path: PathBuf,
        #[source]
        why: Unusable,
    },
}

/// The model's file in the store directory `home`.
#[must_use]
pub fn path(home: &Path) -> PathBuf {
    home.join(FILE)
}

/// The model at `path`.
///
/// # Errors
///
/// `Io` when it cannot be read, `Parse` when it is no model object, `Invalid` when its version is not
/// `VERSION`, a number is not finite or its hash is not its content's.
pub fn read(path: &Path) -> Result<RankModel, RankError> {
    let text = std::fs::read_to_string(path).map_err(|source| RankError::Io { path: path.to_path_buf(), source })?;
    let m: RankModel = serde_json::from_str(&text).map_err(|source| RankError::Parse { path: path.to_path_buf(), source })?;
    m.check().map_err(|why| RankError::Invalid { path: path.to_path_buf(), why })?;
    Ok(m)
}

/// The store `home`'s model for a surface that says why one is refused (`borg status`, `borg debug
/// ope`): None when there is no file. O(file).
///
/// # Errors
///
/// As `read`, but a missing file.
pub fn stored(home: &Path) -> Result<Option<RankModel>, RankError> {
    match read(&path(home)) {
        Err(RankError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        r => r.map(Some),
    }
}

/// The store's model for a hook: None when it is missing or unusable (today's path then; never an
/// error in a hook; `stored` says why). O(file).
#[must_use]
pub fn load(home: &Path) -> Option<RankModel> {
    read(&path(home)).ok()
}

/// Writes `m` as the store's model, through a temporary file and a rename: only a model `read` takes
/// back (`RankModel::check`), so no refit writes a file every later `load` refuses.
///
/// # Errors
///
/// `Invalid` when `read` would refuse it, `Io` when the file cannot be written.
pub fn write(home: &Path, m: &RankModel) -> Result<(), RankError> {
    let p = path(home);
    m.check().map_err(|why| RankError::Invalid { path: p.clone(), why })?;
    let io = |source| RankError::Io { path: p.clone(), source };
    let bytes = serde_json::to_vec(m).map_err(|e| io(std::io::Error::other(e)))?;
    crate::update::write_atomic(&p, &bytes).map_err(io)
}

/// What `refit` left as the store's model: the one it fit and wrote (`fitted`), or one a concurrent
/// refit fit on a newer pool log and wrote first, kept (`fitted` false).
#[derive(Debug, Clone, PartialEq)]
pub struct Refit {
    pub model: RankModel,
    pub fitted: bool,
}

/// Fits the store `home`'s model on its newest `FIT_SESSIONS` sessions (`fit`), measures over the same
/// checks the value of the orders that filled its pools against today's (rank_ope.rs `monitor`, read
/// by `borg status` and the web's Conscience tab), reverts it where that is worse (`reverts`, module
/// doc), and writes it (`write`): one read of the pool log.
/// Detached only (`borg learn`). Refits of two sessions that end together fit unordered, then compare
/// and write under the model's lock (`<file>.lock`, live.rs `hold_serialized`, which no hook takes; a
/// hook's `load` reads the renamed file whole without it): one that finds a model fit on a newer pool
/// log already written (its `trained_ms` later) keeps that one and returns it, not fitted. Without the
/// lock (it cannot be taken) the compare and write run unlocked, and the next refit corrects a model
/// an older log overwrote.
///
/// # Errors
///
/// As `fit` and `write`.
pub fn refit(home: &Path) -> Result<Refit, RankError> {
    let started = std::time::Instant::now();
    let log = logged(home, Some(crate::select::policy::FIT_SESSIONS), None)?;
    let mut m = fit_log(&log, started);
    m.value = crate::rank_ope::monitor(&log);
    m.reverted = reverts(m.value.as_ref());
    let _held = crate::live::hold_serialized(&path(home));
    if let Some(newer) = load(home).filter(|old| old.trained_ms > m.trained_ms) {
        return Ok(Refit { model: newer, fitted: false });
    }
    write(home, &m)?;
    Ok(Refit { model: m, fitted: true })
}

/// The store `home`'s refit at a session end (`borg learn`), detached from any hook: `refit` where it
/// holds a pool log (nothing to fit without one: no file, today's order), counted when this refit fit
/// the model it returns (stats.rs `RANK_FIT`: `n` the rows, `dur_ms` the fit, `why` `learned` where the
/// hooks use it (`RankModel::in_use`), else `reverted` or `today`, `text` its half-life, moved
/// coefficients and positives, and the shown rows left out for want of tokens); a newer model a
/// concurrent refit wrote is returned and not counted again. Fails quietly (a note on stderr): the
/// model it had stays.
pub fn refresh(home: &Path) -> Option<RankModel> {
    if !crate::pools::path(home).exists() {
        return None;
    }
    match refit(home) {
        Ok(Refit { model, fitted: false }) => Some(model),
        Ok(Refit { model: m, fitted: true }) => {
            crate::stats::count(home, crate::stats::RANK_FIT, "", |e| {
                e.n = u64::from(m.rows);
                e.dur_ms = m.fit_ms;
                e.why = match m.today_because() {
                    None => "learned",
                    Some(Today::Reverted) => "reverted",
                    Some(Today::NoLabel | Today::FitFailed) => "today",
                }
                .into();
                let half = m.half_life.map_or("none".to_string(), |h| h.to_string());
                let untokened = if m.untokened > 0 { format!(", {} rows without tokens", m.untokened) } else { String::new() };
                e.text = format!("half-life {half}, {} of {K} moved, {} positives{untokened}", m.moved(), m.positives);
            });
            Some(m)
        }
        Err(e) => {
            eprintln!("borg: the ranking was not refit: {e}");
            None
        }
    }
}

// ---- the pool log ----

/// A pool check as the ranking reads it from `pools.jsonl` (`logged`).
#[derive(Debug, Clone, PartialEq)]
pub struct LoggedCheck {
    /// Its session (an index into `Log::sessions`), its check id and ms.
    pub session: u32,
    pub check: String,
    pub ms: i64,
    /// The order that filled it (pools.rs `rank`: "today" or a model's `hash`); None before R1.
    pub rank: Option<String>,
    /// The best score among its eligible lessons (`CheckAt::top`).
    pub top: f64,
    /// The pool's budget B in tokens and the prefix's lessons (pools.rs `Pooled::budget`, `prefix`; 0
    /// on a line without them).
    pub budget: usize,
    pub prefix: usize,
    /// Every eligible lesson as the line lists them (pools.rs `ids`: the prefix, then what it dropped).
    pub members: Vec<Logged>,
    /// Each member's place in the order that filled the pool (pools.rs `fill`; for a line without it,
    /// `rebuilt_fill`); empty: `members`' own order (`fill_order`).
    pub fill: Vec<u32>,
    /// Under a learned order, each member's place in today's fill order (pools.rs `today`); empty when
    /// the fill order is today's (`today_order`).
    pub today: Vec<u32>,
    /// Its prefix held other lessons than today's order would have put there (pools.rs `moved`): what the
    /// web's ranking view (rank_view.rs) marks; false under today's order and on a line without it.
    pub moved: bool,
}

impl LoggedCheck {
    /// The members in the order that filled the pool (indices into `members`), today's or a model's:
    /// the order every target of an estimate starts from (rank_ope.rs `sets`), never `members`' own,
    /// which is the prefix then what it dropped. O(n).
    #[must_use]
    pub fn fill_order(&self) -> Vec<usize> {
        let n = self.members.len();
        in_order(&self.fill, n).unwrap_or_else(|| (0..n).collect())
    }

    /// The members in today's fill order (indices into `members`): for a check a learned order filled,
    /// the logged places in today's; else the fill order, which is today's (`fill_order`). O(n).
    #[must_use]
    pub fn today_order(&self) -> Vec<usize> {
        in_order(&self.today, self.members.len()).unwrap_or_else(|| self.fill_order())
    }
}

/// The members in the order `places` gives them (each member's place, aligned with the members); None
/// when it is no permutation of 0..n. O(n).
fn in_order(places: &[u32], n: usize) -> Option<Vec<usize>> {
    if places.len() != n {
        return None;
    }
    let mut order = vec![usize::MAX; n];
    for (i, &p) in places.iter().enumerate() {
        let slot = order.get_mut(p as usize)?;
        if *slot != usize::MAX {
            return None;
        }
        *slot = i;
    }
    Some(order)
}

/// Where a member of a line today's order filled stands in today's fill order (whole.rs `fill_order`):
/// the shortlist head (pools.rs `SHORTLIST`: BM25's top ones by score, then the `VECTOR` hits in the
/// index's order), then the ranked rest by score, then the unranked (score 0, newest first). Lower first;
/// None where the line cannot say which of two comes first (two vector hits, two unranked).
fn today_rank(flags: u8, score: f64) -> (u8, Option<f64>) {
    let listed = flags & crate::pools::SHORTLIST != 0;
    match (listed, flags & crate::pools::VECTOR != 0) {
        (true, false) => (0, Some(-score)),
        (true, true) => (1, None),
        _ if score > 0.0 => (2, Some(-score)),
        _ => (3, None),
    }
}

/// Each member's place in the order the fill met them, rebuilt for a line today's order filled that has
/// no `fill` (logged before it): its first `prefix` members are the ones the prefix took and the rest the
/// ones it dropped, each in that order, so the fill order is a merge of the two. A dropped member stands
/// after the taken ones until those leave its `tokens` no room within `room` (the prefix's budget, the
/// skip-greedy rule: a member that still fit would have been taken); past that the two merge by
/// `today_rank` (`ranks`), a taken member first where it cannot say. Exact where the line's scores and
/// flags order the two as the fill did; the scores of a line before R1 are its word match before scope
/// and successors (`bm25q`), so an approximation there. O(n).
fn rebuilt_fill(prefix: usize, room: usize, ranks: &[(u8, Option<f64>)], tokens: &[usize]) -> Vec<u32> {
    let n = ranks.len();
    let prefix = prefix.min(n);
    let after = |a: usize, b: usize| match (ranks[a], ranks[b]) {
        ((ga, Some(ka)), (gb, Some(kb))) if ga == gb => ka > kb,
        ((ga, _), (gb, _)) => ga > gb,
    };
    let mut places = vec![0u32; n];
    let (mut i, mut j, mut used, mut at) = (0, prefix, 0usize, 0u32);
    while i < prefix || j < n {
        let fits = |d: usize| tokens[d] > 0 && used.saturating_add(tokens[d]) <= room;
        let taken_first = j == n || (i < prefix && (fits(j) || !after(i, j)));
        let k = if taken_first { i } else { j };
        if taken_first {
            used = used.saturating_add(tokens[i]);
            i += 1;
        } else {
            j += 1;
        }
        places[k] = at;
        at += 1;
    }
    places
}

/// One eligible lesson of a logged check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Logged {
    /// An index into `Log::lessons`.
    pub lesson: u32,
    /// pools.rs `role` and `pi`.
    pub role: u8,
    pub pi: f64,
    pub member: Member,
    /// Its final verdict at (session, check, lesson) is a change.
    pub changed: bool,
    /// The grade the model gave it where it applied (pools.rs `grade`), 0 for the rest and on a line
    /// without the column: what the web's ranking view (rank_view.rs) shows beside its verdict.
    pub grade: u8,
}

/// The pool log of a store as the ranking reads it: the sessions (oldest first, by their first check)
/// with their first check's ms, the lessons the checks name, and the checks not failed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Log {
    pub sessions: Vec<String>,
    /// Each session's first check (epoch ms), aligned with `sessions` (never decreasing); empty: not
    /// known (`slice` falls back to the session).
    pub starts: Vec<i64>,
    pub lessons: Vec<String>,
    pub checks: Vec<LoggedCheck>,
    /// Lines left out: unreadable, with columns of unequal length, or failed (of the sessions read; an
    /// unreadable head counts wherever it is).
    pub skipped: u32,
}

/// What a line's tokens column falls back to before R1: each wording's line cost (whole.rs `cost`, with
/// the engineer's correction as the live line shows it) by
/// its `ver` (conscience.rs `Challenge::ver`) over every line of the lessons file, so a lesson reworded,
/// moved out or removed since is costed as it was shown; then the lesson's current cost by id.
#[derive(Default)]
struct Costs {
    by_ver: HashMap<String, usize>,
    by_id: HashMap<String, usize>,
}

impl Costs {
    /// From the lessons file `path` (every line that reads as a lesson; a missing file none) and the
    /// store's lessons now. O(file).
    ///
    /// # Errors
    ///
    /// `Io` when the lessons file exists but cannot be read.
    fn of(path: &Path) -> Result<Costs, RankError> {
        // Each line with its engineer's correction, as the live check costs it (hook.rs
        // `conscience::with_corrections`): without it a lesson costs about half its shown line.
        let mut every: Vec<Challenge> = read_or_empty(path)?.lines().filter_map(|line| serde_json::from_str::<Challenge>(line).ok()).collect();
        crate::conscience::with_corrections(path, &mut every);
        let mut now = crate::conscience::load_store_unweighted(path, None);
        crate::conscience::with_corrections(path, &mut now);
        Ok(Costs {
            by_ver: every.iter().map(|l| (l.ver(), crate::whole::cost(l))).collect(),
            by_id: now.iter().map(|l| (l.id.clone(), crate::whole::cost(l))).collect(),
        })
    }

    /// The cost of the wording `ver` of lesson `id`; 0 when neither is known.
    fn get(&self, ver: &str, id: &str) -> usize {
        self.by_ver.get(ver).or_else(|| self.by_id.get(id)).copied().unwrap_or(0)
    }
}

/// What a pool log line holds that the ranking reads, borrowed from the line; the rest is skipped
/// unread.
#[derive(Deserialize)]
struct PoolLine<'a> {
    #[serde(borrow)]
    check: Cow<'a, str>,
    #[serde(borrow)]
    session: Cow<'a, str>,
    ms: i64,
    #[serde(default)]
    failed: bool,
    #[serde(default)]
    budget: usize,
    #[serde(default)]
    prefix: usize,
    #[serde(default, borrow)]
    rank: Option<Cow<'a, str>>,
    #[serde(borrow)]
    ids: Vec<Text<'a>>,
    /// The wording shown (`id@vN#key`), the tokens' fallback before R1 (`Costs`).
    #[serde(default, borrow)]
    ver: Vec<Text<'a>>,
    role: Vec<u8>,
    pi: Vec<f64>,
    bm25q: Vec<f64>,
    w: Vec<f64>,
    trust: Vec<f64>,
    act: Vec<f64>,
    q: Vec<f64>,
    flags: Vec<u8>,
    /// pools.rs `tokens` (R1 on): each lesson's line tokens at the check; empty before.
    #[serde(default)]
    tokens: Vec<u32>,
    /// pools.rs `rel` (R1 on): the relevance today's score used (after successors); empty before, read
    /// as `bm25q`.
    #[serde(default)]
    rel: Vec<f64>,
    /// pools.rs `today` (R1 on): each lesson's place in today's fill order under a learned one.
    #[serde(default)]
    today: Vec<u32>,
    /// pools.rs `fill`: each lesson's place in the order that filled the pool; empty before it was
    /// logged (`rebuilt_fill`).
    #[serde(default)]
    fill: Vec<u32>,
    /// pools.rs `s`: the exploration share, so the prefix's budget (whole.rs `prefix_tokens`); 0 before it.
    #[serde(default)]
    s: f64,
    /// pools.rs `grade` and `moved` (`Logged::grade`, `LoggedCheck::moved`).
    #[serde(default)]
    grade: Vec<u8>,
    #[serde(default)]
    moved: bool,
}

impl PoolLine<'_> {
    /// Every column as long as `ids` (`ver`, `tokens`, `rel`, `today`, `fill` and `grade` may be empty).
    fn aligned(&self) -> bool {
        let n = self.ids.len();
        [self.role.len(), self.pi.len(), self.bm25q.len(), self.w.len(), self.trust.len(), self.act.len(), self.q.len(), self.flags.len()]
            .iter()
            .all(|l| *l == n)
            && [self.ver.len(), self.tokens.len(), self.rel.len(), self.today.len(), self.fill.len(), self.grade.len()].iter().all(|l| *l == 0 || *l == n)
    }
}

/// What an outcome line holds that the verdict join reads, borrowed from the line.
#[derive(Deserialize)]
struct VerdictLine<'a> {
    #[serde(borrow)]
    kind: Cow<'a, str>,
    #[serde(default, borrow)]
    session: Cow<'a, str>,
    #[serde(default, borrow)]
    check: Cow<'a, str>,
    #[serde(default, borrow)]
    channel: Cow<'a, str>,
    #[serde(default, borrow)]
    lessons: Vec<Text<'a>>,
}

/// Per session of `sessions` (the ones the fit reads), per check, the lessons whose final verdict in
/// `text` (an outcome log) is a change: each (session, check, lesson)'s verdicts in log order folded by
/// select/summary.rs `fold_final` (the rule wording_replay.rs `finals` joins by too); another session's
/// verdicts are skipped before they are held. O(R).
fn changed_in(text: &str, sessions: &HashMap<&str, u32>) -> Changed {
    use crate::select::summary::{Label, fold_final};
    let mut last: HashMap<Key, Label> = HashMap::new();
    for line in text.lines() {
        // Every verdict kind is `asked_…`; the rest is skipped unparsed.
        if !line.contains("\"asked_") {
            continue;
        }
        let Ok(o) = serde_json::from_str::<VerdictLine>(line) else { continue };
        if !sessions.contains_key(o.session.as_ref()) {
            continue;
        }
        let (session, check) = (&o.session, &o.check);
        fold_final(&mut last, &o.kind, &o.channel, check, o.lessons.into_iter().map(|l| (session.clone(), check.clone(), l.0)));
    }
    let mut out = Changed::new();
    for ((s, c, l), label) in last {
        if label == Label::Changed {
            out.entry(s.into_owned()).or_default().entry(c.into_owned()).or_default().insert(l.into_owned());
        }
    }
    out
}

/// A verdict's (session, check, lesson), borrowed from its line.
type Key<'a> = (Cow<'a, str>, Cow<'a, str>, Cow<'a, str>);

/// `changed_in`'s result: session → check → the lessons whose final verdict is a change.
type Changed = HashMap<String, HashMap<String, HashSet<String>>>;

/// Reads a file into a string, a missing one as empty.
fn read_or_empty(path: &Path) -> Result<String, RankError> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(RankError::Io { path: path.to_path_buf(), source }),
    }
}

/// The pool log of the store `home` (`Log`): the checks of its newest `sessions` sessions (all with
/// None) before `before` (epoch ms, all with None), each eligible lesson with its features' inputs and
/// its verdict joined from the outcomes. A lesson's score is today's (`score_of` its `rel`, else its
/// `bm25q` on a line before R1). Its tokens come from the line's `tokens` column, else from the cost of
/// the wording the line names (`Costs`), else 0 (`rows` counts those it leaves out). Two passes: the
/// sessions from each line's leading fields (jsonl.rs `lead`), then a borrowed parse of the kept lines.
/// O(file).
///
/// # Errors
///
/// `Io` when the pool log, the outcomes or (for a line without tokens) the lessons file exist but
/// cannot be read.
pub fn logged(home: &Path, sessions: Option<usize>, before: Option<i64>) -> Result<Log, RankError> {
    let pools = read_or_empty(&crate::pools::path(home))?;
    let lessons_file = home.join("lessons.jsonl");
    // A line's session and ms from its leading fields (pools.rs writes them first); None for a line
    // without them.
    let head = |line| -> Option<(Cow<str>, i64)> {
        let [s, ms] = crate::jsonl::lead(line, ["session", "ms"])?;
        let (crate::jsonl::Scalar::Str(s), Some(ms)) = (s, ms.as_i64()) else { return None };
        Some((s, ms))
    };
    let mut log = Log::default();
    // The sessions by their first check before `before`, ties in log order.
    let mut first: HashMap<Cow<str>, (i64, usize)> = HashMap::new();
    for (i, line) in pools.lines().enumerate() {
        let Some((s, ms)) = head(line) else {
            log.skipped += 1;
            continue;
        };
        if before.is_some_and(|b| ms >= b) {
            continue;
        }
        let e = first.entry(s).or_insert((ms, i));
        e.0 = e.0.min(ms);
    }
    let mut order: Vec<(Cow<str>, (i64, usize))> = first.into_iter().collect();
    order.sort_by_key(|(_, (ms, i))| (*ms, *i));
    let keep = order.len().saturating_sub(sessions.unwrap_or(usize::MAX));
    let order = &order[keep..];
    let tick: HashMap<&str, u32> = order.iter().enumerate().map(|(t, (s, _))| (s.as_ref(), t as u32)).collect();
    log.sessions = order.iter().map(|(s, _)| s.to_string()).collect();
    log.starts = order.iter().map(|(_, (ms, _))| *ms).collect();
    if order.is_empty() {
        return Ok(log);
    }
    let changed = changed_in(&read_or_empty(&crate::outcome::path_beside(&lessons_file))?, &tick);
    let mut lesson_at: HashMap<String, u32> = HashMap::new();
    let mut cost: Option<Costs> = None;
    for line in pools.lines() {
        if !head(line).is_some_and(|(s, ms)| tick.contains_key(s.as_ref()) && before.is_none_or(|b| ms < b)) {
            continue;
        }
        let Ok(p) = serde_json::from_str::<PoolLine>(line) else {
            log.skipped += 1;
            continue;
        };
        let Some(&t) = tick.get(p.session.as_ref()) else { continue };
        if p.failed || !p.aligned() {
            log.skipped += 1;
            continue;
        }
        if p.tokens.is_empty() && cost.is_none() {
            cost = Some(Costs::of(&lessons_file)?);
        }
        let here = changed.get(p.session.as_ref()).and_then(|by| by.get(p.check.as_ref()));
        let rel = if p.rel.is_empty() { &p.bm25q } else { &p.rel };
        let scores: Vec<f64> = (0..p.ids.len()).map(|j| score_of(rel[j], p.w[j], p.trust[j])).collect();
        let top = scores.iter().copied().fold(0.0, f64::max);
        let members: Vec<Logged> = (0..p.ids.len())
            .map(|j| {
                let id: &str = &p.ids[j];
                let lesson = match lesson_at.get(id) {
                    Some(&l) => l,
                    None => {
                        let l = lesson_at.len() as u32;
                        lesson_at.insert(id.to_string(), l);
                        l
                    }
                };
                let tokens = match p.tokens.get(j) {
                    Some(t) => *t as usize,
                    None => cost.as_ref().map_or(0, |c| c.get(p.ver.get(j).map_or("", |v| &**v), id)),
                };
                let member =
                    Member { score: scores[j], w: p.w[j], trust: p.trust[j], act: p.act[j], q: p.q[j], vector: p.flags[j] & crate::pools::VECTOR != 0, tokens };
                let grade = p.grade.get(j).copied().unwrap_or(0);
                Logged { lesson, role: p.role[j], pi: p.pi[j], member, changed: here.is_some_and(|ls| ls.contains(id)), grade }
            })
            .collect();
        // The order that filled the pool: logged, else rebuilt for a line today's order filled (a learned
        // order has logged it since it first filled one).
        let today_filled = p.rank.as_deref().is_none_or(|r| r.is_empty() || r == crate::pools::TODAY);
        let fill = if in_order(&p.fill, members.len()).is_some() || !today_filled {
            p.fill
        } else {
            let cut = members.len() > p.prefix;
            let room = if cut { crate::whole::prefix_tokens(p.budget, p.s) } else { p.budget };
            let ranks: Vec<(u8, Option<f64>)> = (0..members.len()).map(|j| today_rank(p.flags[j], scores[j])).collect();
            let tokens: Vec<usize> = members.iter().map(|m| m.member.tokens).collect();
            rebuilt_fill(p.prefix, room, &ranks, &tokens)
        };
        log.checks.push(LoggedCheck {
            session: t,
            check: p.check.into_owned(),
            ms: p.ms,
            rank: p.rank.map(Cow::into_owned),
            top,
            budget: p.budget,
            prefix: p.prefix,
            members,
            fill,
            today: p.today,
            moved: p.moved,
        });
    }
    let mut names = vec![String::new(); lesson_at.len()];
    for (id, i) in lesson_at {
        names[i as usize] = id;
    }
    log.lessons = names;
    Ok(log)
}

impl Log {
    /// The time slice of check `c` (module doc, "Training rows"): the place in `sessions` of the newest
    /// session that started at or before it, never before its own session's; its session's place where
    /// `starts` is not known. A row's tick: its age and the half-life's prequential choice read when its
    /// check ran, not when its session began. O(log sessions).
    #[must_use]
    pub fn slice(&self, c: &LoggedCheck) -> u32 {
        if self.starts.len() != self.sessions.len() {
            return c.session;
        }
        let started = self.starts.partition_point(|&s| s <= c.ms);
        u32::try_from(started.saturating_sub(1)).unwrap_or(u32::MAX).max(c.session)
    }
}

// ---- the fit ----

/// A fit's training rows (`rows`): the design [1, x − c] per row, its weight (1/π normalised to mean
/// 1, over the sample rate for a sampled negative), label and lesson level, and its tick (its check's
/// time slice, `Log::slice`).
#[derive(Debug, Clone, Default)]
pub struct Rows {
    obs: Vec<Obs<D, F>>,
    tick: Vec<u32>,
    /// The lesson of each level.
    lessons: Vec<String>,
    center: [f64; K],
    sessions: u32,
    shown: u32,
    positives: u32,
    neg_rate: f64,
    /// Shown members with `features` left out for want of their tokens.
    untokened: u32,
}

/// A uniform number in [0, 1) from a hash of (session, check, lesson): the negatives' sample draw,
/// the same at every fit.
fn sample_draw(session: &str, check: &str, lesson: &str) -> f64 {
    let mut h = blake3::Hasher::new();
    for p in [b"borg-rank-sample".as_slice(), session.as_bytes(), check.as_bytes(), lesson.as_bytes()] {
        h.update(p);
        h.update(b"\0");
    }
    let mut first = [0u8; 8];
    first.copy_from_slice(&h.finalize().as_bytes()[..8]);
    // The top 53 bits as a double in [0, 1).
    (u64::from_le_bytes(first) >> 11) as f64 / (1u64 << 53) as f64
}

/// The training rows of `log` (module doc): its shown members (role ≠ 0, π > 0) with `features` and
/// known tokens (those without counted, `RankModel::untokened`), every positive and the negatives
/// sampled at min(1, `neg_target` / negatives). O(rows).
#[must_use]
pub fn rows(log: &Log, neg_target: usize) -> Rows {
    struct Row {
        x: Features,
        y: bool,
        w: f64,
        lesson: u32,
        tick: u32,
        draw: f64,
    }
    let mut all: Vec<Row> = Vec::new();
    let mut untokened = 0u32;
    for c in &log.checks {
        let tick = log.slice(c);
        for m in &c.members {
            if m.role == crate::pools::NOT_SHOWN || m.pi.is_nan() || m.pi <= 0.0 {
                continue;
            }
            let Some(x) = features(&m.member, c.top) else { continue };
            if m.member.tokens == 0 {
                untokened += 1;
                continue;
            }
            let id = log.lessons.get(m.lesson as usize).map_or("", String::as_str);
            let session = log.sessions.get(c.session as usize).map_or("", String::as_str);
            all.push(Row { x, y: m.changed, w: 1.0 / m.pi, lesson: m.lesson, tick, draw: sample_draw(session, &c.check, id) });
        }
    }
    let mut r = Rows { sessions: log.sessions.len() as u32, shown: all.len() as u32, neg_rate: 1.0, untokened, ..Rows::default() };
    if all.is_empty() {
        return r;
    }
    let mean = all.iter().map(|a| a.w).sum::<f64>() / all.len() as f64;
    let negatives = all.iter().filter(|a| !a.y).count();
    r.neg_rate = if negatives > neg_target { neg_target as f64 / negatives as f64 } else { 1.0 };
    let kept: Vec<&Row> = all.iter().filter(|a| a.y || a.draw < r.neg_rate).collect();
    let weight = |a: &Row| a.w / mean / if a.y { 1.0 } else { r.neg_rate };
    let total: f64 = kept.iter().map(|a| weight(a)).sum();
    r.center = std::array::from_fn(|k| kept.iter().map(|a| weight(a) * a.x[k]).sum::<f64>() / total);
    let mut level: HashMap<u32, usize> = HashMap::new();
    for a in kept {
        let next = level.len();
        let l = *level.entry(a.lesson).or_insert_with(|| {
            r.lessons.push(log.lessons.get(a.lesson as usize).cloned().unwrap_or_default());
            next
        });
        let mut x = [1.0; D];
        for k in 0..K {
            x[k + 1] = a.x[k] - r.center[k];
        }
        r.obs.push(Obs { x, y: f64::from(u8::from(a.y)), w: weight(a), lv: [Some(l)] });
        r.tick.push(a.tick);
        r.positives += u32::from(a.y);
    }
    r
}

/// The priors (module doc): the intercept N(logit of the weighted base rate, `PRIOR_SD`²), so its
/// prior sits where the rows put it and never pulls the slopes; each feature N(`MEANS`ₖ, `PRIOR_SD`²),
/// its sd fixed (I3's prior sd, centred on today's order, not I3's means of 0).
fn spec(base: f64) -> [Coef; D] {
    let mut s = [Coef { mean: 0.0, sd: PRIOR_SD, ard: false, nonpos: false }; D];
    s[0].mean = (base / (1.0 - base)).ln();
    for k in 0..K {
        s[k + 1].mean = MEANS[k];
    }
    s
}

/// Kish's effective sample size (Σw)² / Σw² of the weights `w`, 0 without weight. O(n).
pub(crate) fn kish(w: impl IntoIterator<Item = f64>) -> f64 {
    let (s, s2) = w.into_iter().fold((0.0, 0.0), |(s, s2), w| (s + w, s2 + w * w));
    if s2 > 0.0 { s * s / s2 } else { 0.0 }
}

/// The model `r` supports (module doc): `glmm::eb` under `spec` (every feature's prior sd fixed at
/// `PRIOR_SD` around `MEANS`, the lesson effects' spread by EM), its half-life by prequential
/// likelihood (`glmm::half_life`, over the time slices of `Log::slice`), refit on the aged weights. No
/// gate: the fit is the store's learned order, and its measured value reverts it (`refit`,
/// `reverts`). The prior (`RankModel::prior`, today's order) without a positive and a negative label
/// (Method: the likelihood has no direction then) or when a fit fails (`or_prior`: a singular system, a
/// number that is not finite, or Newton stopped short of its optimum; `converged` false). O(Newton
/// steps × rows × K²).
#[must_use]
pub fn fit_rows(r: &Rows) -> RankModel {
    let m = RankModel {
        sessions: r.sessions,
        shown: r.shown,
        rows: r.obs.len() as u32,
        positives: r.positives,
        neg_rate: r.neg_rate,
        untokened: r.untokened,
        ..RankModel::prior()
    };
    let (sw, swy) = r.obs.iter().fold((0.0, 0.0), |(a, b), o| (a + o.w, b + o.w * o.y));
    if r.positives == 0 || swy >= sw {
        return m;
    }
    let spec = spec(swy / sw);
    let levels = [r.lessons.len()];
    let fitted = glmm::eb(&r.obs, levels, &spec, None).and_then(|base| {
        let h = glmm::half_life(&r.obs, &r.tick, levels, &base, &spec);
        let aged: Vec<Obs<D, F>> =
            r.obs.iter().zip(&r.tick).map(|(o, t)| Obs { w: o.w * glmm::decay(r.sessions.saturating_sub(*t), h), ..o.clone() }).collect();
        glmm::eb(&aged, levels, &spec, Some(&base)).map(|est| from_est(&est, r, h, kish(aged.iter().map(|o| o.w))))
    });
    or_prior(fitted, m)
}

/// The fit `fitted` where it succeeded, else `prior` (today's order) marked `converged` false
/// (`Today::FitFailed`): no fit at all (a singular system), a number that is not finite (`check`), or a
/// fit Newton did not take to its optimum (glmm.rs `Est::converged`: `MAX_NEWTON` steps, or a step
/// that could not improve while still large), whose coefficients are not the estimate's. So a model that
/// fills the pools always converged, and `converged` false always means today's order. O(K + L).
fn or_prior(fitted: Option<RankModel>, mut prior: RankModel) -> RankModel {
    match fitted {
        Some(fit) if fit.converged && fit.check().is_ok() => fit,
        _ => {
            prior.converged = false;
            prior
        }
    }
}

/// The model of the estimate `est` on the rows `r`, half-life `h`, effective sample size `ess`.
fn from_est(est: &Est<D, F>, r: &Rows, h: Option<u32>, ess: f64) -> RankModel {
    let mut m = RankModel {
        intercept: est.beta[0],
        coef: std::array::from_fn(|k| est.beta[k + 1]),
        sd: std::array::from_fn(|k| est.cov[k + 1][k + 1].max(0.0).sqrt()),
        center: r.center,
        lessons: r.lessons.iter().cloned().zip(est.u[0].iter().copied()).collect(),
        spread: est.spread[0],
        half_life: h,
        ess,
        converged: est.converged,
        sessions: r.sessions,
        shown: r.shown,
        rows: r.obs.len() as u32,
        positives: r.positives,
        neg_rate: r.neg_rate,
        untokened: r.untokened,
        ..RankModel::prior()
    };
    m.hash = m.content_hash();
    m
}

/// The store `home`'s model (module doc), fit on its newest `FIT_SESSIONS` sessions' checks before
/// `before` (epoch ms; None: all) (`fit_log`). Detached only.
///
/// # Errors
///
/// `Io` when the pool log or the outcomes exist but cannot be read.
pub fn fit(home: &Path, before: Option<i64>) -> Result<RankModel, RankError> {
    let started = std::time::Instant::now();
    let log = logged(home, Some(crate::select::policy::FIT_SESSIONS), before)?;
    Ok(fit_log(&log, started))
}

/// The model of `log` (`fit_rows` of its `rows`), with the newest check it read, its wall time since
/// `started` and the time it was fit.
fn fit_log(log: &Log, started: std::time::Instant) -> RankModel {
    let mut m = fit_rows(&rows(log, NEG_TARGET));
    m.trained_ms = log.checks.iter().map(|c| c.ms).max().unwrap_or(0);
    m.fit_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    m.at_ms = crate::learn::now_ms();
    m
}

#[cfg(test)]
pub(crate) mod tests {
    // Not production code: tests may unwrap, expect and panic (docs/design/errors.md).
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::memory::Rng;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-rank-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn lesson(id: &str, origin_ms: i64, weight: f64, trust: f64) -> Challenge {
        let mut c: Challenge = serde_json::from_value(serde_json::json!({"id": id, "origin_ms": origin_ms, "question": format!("q {id}")})).unwrap();
        c.weight = weight;
        c.trust = trust;
        c
    }

    /// A model with every coefficient at its prior mean but a fitted-looking intercept and centre:
    /// a fit that left every slope at its prior mean.
    fn at_means() -> RankModel {
        let mut m = RankModel { intercept: -7.3, center: [3.1, -0.2, 0.4, 4.0, 0.3, 0.1, 0.5, 0.2], ..RankModel::prior() };
        m.hash = m.content_hash();
        m
    }

    /// At the prior, and with every coefficient at its mean under any intercept and centre, the model
    /// departs from today's by nothing (`RankModel::ratio` 1 exactly), so the order a pool fills in
    /// (`anchored`) is today's ranking (conscience.rs `rank_raw_in`) on random checks with exact ties
    /// (same score, other origins), near ties (adjacent floats), a zero match and odd weights, trusts and
    /// tokens; where today's order ranks by the score each anchor is the score itself.
    #[test]
    fn coefficients_at_their_means_order_as_today() {
        let mut rng = Rng::new(7);
        for check in 0..200 {
            let n = 1 + (rng.next_u64() % 40) as usize;
            let mut cs: Vec<Challenge> = (0..n)
                .map(|i| {
                    let w = if i % 7 == 0 { 1.0 } else { 0.05 + 2.0 * rng.unit() };
                    let t = if i % 5 == 0 { NEUTRAL } else { 0.1 + 0.9 * rng.unit() };
                    lesson(&format!("L{check}-{i}"), (rng.next_u64() % 50) as i64, w, t)
                })
                .collect();
            let mut raw: Vec<f64> = (0..n).map(|_| if rng.unit() < 0.1 { 0.0 } else { 200.0 * rng.unit() }).collect();
            // Exact ties: the same relevance, weight and trust; near ties: the next float.
            if n > 3 {
                raw[1] = raw[0];
                raw[2] = raw[0].next_up();
                (cs[1].weight, cs[1].trust) = (cs[0].weight, cs[0].trust);
                (cs[2].weight, cs[2].trust) = (cs[0].weight, cs[0].trust);
            }
            let ranked = conscience::rank_raw_in(&cs, raw, &conscience::Names::default(), &HashMap::new());
            let top = ranked.first().map_or(0.0, |r| r.0);
            let vector: Vec<String> = cs.iter().step_by(3).map(|c| c.id.clone()).collect();
            let q: HashMap<String, f64> = cs.iter().map(|c| (c.id.clone(), rng.unit() - 0.5)).collect();
            let at = CheckAt { early: false, top, vector: &vector, q: Some(&q) };
            let tokens = |c: &Challenge| 1 + c.id.len() * 7 % 90;
            let scores: Vec<f64> = ranked.iter().map(|r| r.0).collect();
            assert_eq!(anchors(&scores), scores, "check {check}: today's ranking orders by the score");
            for m in [RankModel::prior(), at_means()] {
                let ratio: Vec<f64> = ranked.iter().map(|(s, c)| m.ratio(&Member::of(&at, *s, c, tokens(c)), top, &c.id)).collect();
                assert!(ratio.iter().all(|r| *r == 1.0), "check {check}: {ratio:?}");
                // A stable sort: even a full tie (same score, same origin) keeps its place.
                let order: Vec<usize> = anchored(&scores, |i, _| ratio[i]).into_iter().map(|(i, _)| i).collect();
                let members: Vec<(Member, &str)> = ranked.iter().map(|(s, c)| (Member::of(&at, *s, c, tokens(c)), c.id.as_str())).collect();
                assert_eq!(m.anchored(&members, top).into_iter().map(|(i, _)| i).collect::<Vec<_>>(), order, "check {check}");
                assert_eq!(order, (0..ranked.len()).collect::<Vec<_>>(), "check {check}");
            }
        }
    }

    use crate::conscience;

    /// The early `asked` records read their features by position (outcome.rs `features`): the names
    /// written so far keep their places; a new feature is appended after them.
    #[test]
    fn the_feature_names_only_grow_at_their_end() {
        let logged_since_r1 = ["ln_bm25", "ln_w", "ln_trust", "ln_tokens", "relative", "vector", "act", "q"];
        assert_eq!(NAMES[..logged_since_r1.len()], logged_since_r1, "append only: early asked records read features by position");
    }

    /// A score of 0 (no match, a weight or a trust of 0) has no features and moves nothing (ratio 1),
    /// even under a model off its prior: its anchor keeps it behind every lesson today ranks.
    #[test]
    fn a_zero_score_has_no_features_and_moves_nothing() {
        let mut m = at_means();
        m.coef[VECTOR] = 2.0;
        for (score, w, trust) in [(0.0, 1.0, 0.5), (0.0, 0.0, 0.5), (0.0, 1.0, 0.0), (f64::NAN, 1.0, 0.5)] {
            let x = Member { score, w, trust, act: 0.0, q: 0.0, vector: true, tokens: 40 };
            assert!(features(&x, 1.0).is_none());
            assert_eq!(m.ratio(&x, 1.0, "A"), 1.0);
        }
        let x = Member { score: score_of(3.0, 0.8, 0.6), w: 0.8, trust: 0.6, act: 0.2, q: 0.1, vector: true, tokens: 0 };
        let f = features(&x, 2.0 * x.score).unwrap();
        // The four ln terms are ln(score) + ln(tokens), tokens 0 read as 1.
        assert!((f[LN_BM25] + f[LN_W] + f[LN_TRUST] + f[LN_TOKENS] - x.score.ln()).abs() < 1e-12);
        assert_eq!((f[RELATIVE], f[VECTOR], f[ACT], f[Q]), (0.5, 1.0, 0.2, 0.1));
        assert!(m.ratio(&x, 1.0, "A") > 1.0, "a vector hit, under a positive vector coefficient");
    }

    /// Synthetic logged checks: `sessions` sessions of `checks` checks of `n` members, each with a
    /// random score, weight, trust, tokens, vector flag and act, labelled from P = σ(base + Σ ln terms
    /// centred + `vector`·vector + `act`·act) where `effect(session)` gives (vector, act) per session.
    fn synthetic(seed: u64, sessions: u32, checks: u32, n: u32, effect: impl Fn(u32) -> (f64, f64)) -> Log {
        let mut rng = Rng::new(seed);
        let mut log =
            Log { sessions: (0..sessions).map(|s| format!("s{s}")).collect(), lessons: (0..200).map(|l| format!("L{l}")).collect(), ..Log::default() };
        for s in 0..sessions {
            let (bv, ba) = effect(s);
            for c in 0..checks {
                let members: Vec<Logged> = (0..n)
                    .map(|_| {
                        let (rel, w, trust) = (1.0 + 100.0 * rng.unit(), 0.3 + 1.5 * rng.unit(), 0.3 + 0.7 * rng.unit());
                        let member = Member {
                            score: score_of(rel, w, trust),
                            w,
                            trust,
                            act: rng.unit() * 2.0 - 1.0,
                            q: 0.0,
                            vector: rng.unit() < 0.3,
                            tokens: 20 + (rng.next_u64() % 80) as usize,
                        };
                        // ln(score·tokens) around its typical value (≈ 7.7 here).
                        let eta = -3.5 + (member.score * member.tokens as f64).ln() - 7.7 + bv * f64::from(u8::from(member.vector)) + ba * member.act;
                        let changed = rng.unit() < glmm::sigmoid(eta);
                        Logged { lesson: (rng.next_u64() % 200) as u32, role: 1, pi: 1.0, member, changed, grade: 0 }
                    })
                    .collect();
                let top = members.iter().map(|m| m.member.score).fold(0.0, f64::max);
                log.checks.push(LoggedCheck {
                    session: s,
                    check: format!("c{s}-{c}"),
                    ms: i64::from(s),
                    rank: None,
                    top,
                    budget: 0,
                    prefix: 0,
                    members,
                    fill: Vec::new(),
                    today: Vec::new(),
                    moved: false,
                });
            }
        }
        log
    }

    /// A line without `fill` rebuilds the order the fill met its lessons in from the prefix's and the
    /// dropped ones' orders: a dropped lesson stands after the taken ones while it would still have fit
    /// (S 10 then X 10 within 15), then by today's order (X, on the shortlist, before the vector hit V
    /// the prefix took after skipping it). Places that are no permutation read as none.
    #[test]
    fn a_line_without_fill_rebuilds_the_fill_order() {
        let ranks = [
            today_rank(crate::pools::SHORTLIST, 5.0),
            today_rank(crate::pools::SHORTLIST | crate::pools::VECTOR, 1.0),
            today_rank(crate::pools::SHORTLIST, 4.5),
        ];
        assert_eq!(rebuilt_fill(2, 15, &ranks, &[10, 3, 10]), [0, 2, 1]);
        assert_eq!(rebuilt_fill(2, 25, &ranks, &[10, 3, 10]), [0, 1, 2], "X would still have fit: after both taken");
        let plain = [today_rank(0, 4.0), today_rank(0, 2.0), today_rank(0, 3.0), today_rank(0, 1.0)];
        assert_eq!(rebuilt_fill(2, 85, &plain, &[40, 30, 50, 30]), [0, 2, 1, 3]);
        assert_eq!(in_order(&[0, 2, 1, 3], 4), Some(vec![0, 2, 1, 3]));
        assert_eq!((in_order(&[0, 0], 2), in_order(&[2, 0], 2), in_order(&[0], 2)), (None, None, None));
    }

    /// Strong synthetic evidence (vector +1.5 on 12,000 rows) moves its coefficient there and leaves the
    /// ones it does not support near their means, within their posterior sds; with no gate the fit is the
    /// store's learned order.
    #[test]
    fn strong_evidence_moves_a_coefficient() {
        let strong = fit_rows(&rows(&synthetic(1, 30, 4, 100, |_| (1.5, 0.0)), usize::MAX));
        assert!(strong.positives > 200 && strong.converged && strong.in_use(), "{strong:?}");
        assert!((strong.coef[VECTOR] - 1.5).abs() < 0.4, "vector {}", strong.coef[VECTOR]);
        assert!((strong.coef[VECTOR] - MEANS[VECTOR]) / strong.sd[VECTOR] > 10.0, "{strong:?}");
        // The rest within three posterior sds of their means (the fixed prior leaves `relative`, which
        // shares the score's ln terms, wider: 0.56 ± 0.34 at seed 1); `q`, 0 in every row, keeps its prior.
        for k in [LN_BM25, LN_W, LN_TRUST, LN_TOKENS, RELATIVE, ACT] {
            assert!((strong.coef[k] - MEANS[k]).abs() < 3.0 * strong.sd[k], "{} {} ± {}", NAMES[k], strong.coef[k], strong.sd[k]);
        }
        assert!(strong.coef[Q] == 0.0 && (strong.sd[Q] - PRIOR_SD).abs() < 1e-9, "{strong:?}");
    }

    /// After a shift (act's effect flips from +2 to −2 for the newest 8 sessions) the prequential choice
    /// picks a short half-life; without one it forgets nothing.
    #[test]
    fn the_half_life_shortens_after_a_shift() {
        for seed in [4, 5] {
            let steady = fit_rows(&rows(&synthetic(seed, 40, 2, 60, |_| (0.0, 2.0)), usize::MAX));
            assert_eq!(steady.half_life, None, "seed {seed}");
            let shifted = fit_rows(&rows(&synthetic(seed, 40, 2, 60, |s| (0.0, if s < 32 { 2.0 } else { -2.0 })), usize::MAX));
            assert!(shifted.half_life.is_some_and(|h| h <= 16), "seed {seed}: {:?}", shifted.half_life);
        }
    }

    /// No positive label, or no negative one: the prior, its key today's order, and the hooks fill in
    /// today's order for want of a label (`Today::NoLabel`).
    #[test]
    fn no_positive_is_the_prior() {
        let mut log = synthetic(4, 5, 2, 20, |_| (0.0, 0.0));
        log.checks.iter_mut().flat_map(|c| c.members.iter_mut()).for_each(|m| m.changed = false);
        let m = fit_rows(&rows(&log, usize::MAX));
        assert!(m.is_prior() && m.rows == 200 && m.positives == 0);
        assert_eq!(m.hash, RankModel::prior().hash);
        assert_eq!((m.today_because(), m.in_use()), (Some(Today::NoLabel), false));
        log.checks.iter_mut().flat_map(|c| c.members.iter_mut()).for_each(|m| m.changed = true);
        let all = fit_rows(&rows(&log, usize::MAX));
        assert!(all.is_prior() && all.positives == 200 && all.today_because() == Some(Today::NoLabel), "{all:?}");
    }

    /// The one predicate the hook reads (`in_use`): a learned model, unless reverted; the prior never;
    /// a failed fit says so.
    #[test]
    fn a_reverted_model_is_not_in_use() {
        let mut m = RankModel { lessons: [("A".to_string(), 1.0)].into(), ..RankModel::prior() };
        assert_eq!((m.in_use(), m.today_because()), (true, None));
        let worse = Monitor { since_ms: 1, checks: 40, sessions: 9, differed: 6, mean: -0.4, lo: -0.7, hi: -0.1 };
        let unsure = Monitor { hi: 0.2, ..worse };
        assert!(reverts(Some(&worse)) && !reverts(Some(&unsure)) && !reverts(None));
        // Below `REVERT_SESSIONS` sessions that differ the interval cannot resolve its tail: one session,
        // or three, never revert, however far below 0; a file from before `differed` reads 0.
        for differed in [0, 1, REVERT_SESSIONS - 1] {
            assert!(!reverts(Some(&Monitor { differed, ..worse })), "{differed}");
        }
        assert!(reverts(Some(&Monitor { differed: REVERT_SESSIONS, ..worse })));
        m.reverted = true;
        assert_eq!((m.in_use(), m.today_because()), (false, Some(Today::Reverted)));
        let failed = RankModel { converged: false, ..RankModel::prior() };
        assert_eq!(failed.today_because(), Some(Today::FitFailed));
    }

    /// A fit Newton did not take to its optimum never fills the pools: `fit_rows` keeps the prior, marked
    /// not converged, so `converged` false means today's order (`Today::FitFailed`) and a model in use
    /// always converged. A converged fit is kept as it is; no fit at all is the failed prior too.
    #[test]
    fn a_fit_that_did_not_converge_is_the_failed_prior() {
        let base = RankModel { sessions: 7, rows: 40, positives: 3, ..RankModel::prior() };
        let mut fit = RankModel { lessons: [("A".to_string(), 1.0)].into(), coef: [1.2, 1.0, 1.0, 1.0, 0.1, 0.0, 0.0, 0.0], ..base.clone() };
        fit.hash = fit.content_hash();
        assert_eq!(or_prior(Some(fit.clone()), base.clone()), fit);
        assert!(fit.in_use());
        let short = RankModel { converged: false, ..fit };
        assert!(short.check().is_ok(), "finite and hashed: only its convergence fails it");
        let kept = or_prior(Some(short), base.clone());
        assert!(kept.is_prior() && !kept.converged && kept.today_because() == Some(Today::FitFailed), "{kept:?}");
        assert_eq!((kept.sessions, kept.rows, kept.positives), (7, 40, 3), "what it read stays");
        assert_eq!(or_prior(None, base.clone()).today_because(), Some(Today::FitFailed));
    }

    /// Negatives are sampled by their hash at the rate that keeps about the target, weighted back so
    /// the weights still sum to the rows read; every positive stays.
    #[test]
    fn negatives_are_sampled_and_weighted_back() {
        let log = synthetic(5, 20, 4, 100, |_| (1.0, 0.0));
        let all = rows(&log, usize::MAX);
        let few = rows(&log, 2_000);
        assert_eq!(few.positives, all.positives);
        let negatives = all.obs.len() - all.positives as usize;
        assert!((few.neg_rate - 2_000.0 / negatives as f64).abs() < 1e-12);
        let kept = few.obs.len() - few.positives as usize;
        assert!((kept as f64 - 2_000.0).abs() < 200.0, "{kept}");
        let total = |r: &Rows| r.obs.iter().map(|o| o.w).sum::<f64>();
        assert!((total(&few) / total(&all) - 1.0).abs() < 0.05, "{} {}", total(&few), total(&all));
        assert_eq!(rows(&log, 2_000).obs.len(), few.obs.len(), "the same sample every time");
    }

    /// The model file: written and read back equal; malformed, of another version, tampered or not
    /// finite: refused by `read`, None by `load`; missing: None.
    #[test]
    fn the_model_file_round_trips_and_refuses_what_it_cannot_use() {
        let d = tmp("file");
        assert!(load(&d).is_none());
        let mut m = fit_rows(&rows(&synthetic(6, 6, 2, 40, |_| (1.0, 0.0)), usize::MAX));
        m.fit_ms = 12;
        m.at_ms = 34;
        m.value = Some(Monitor { since_ms: 5, checks: 40, sessions: 9, differed: 6, mean: -0.4, lo: -0.7, hi: -0.1 });
        m.reverted = true;
        write(&d, &m).unwrap();
        assert_eq!(read(&path(&d)).unwrap(), m);
        assert_eq!(load(&d), Some(m.clone()));
        assert!(load(&d).is_some_and(|l| l.reverted && !l.in_use()), "the revert survives the file");
        let text = std::fs::read_to_string(path(&d)).unwrap();
        // A file written before the revert, by the held-out gate: its `ard` and `preq` are not read, and
        // without `reverted` it is not reverted.
        let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
        let obj = old.as_object_mut().unwrap();
        obj.remove("reverted");
        obj.insert("ard".into(), serde_json::json!(vec![1.0; K]));
        obj.insert("preq".into(), serde_json::json!([-21.6, -39.0]));
        std::fs::write(path(&d), old.to_string()).unwrap();
        assert_eq!(read(&path(&d)).unwrap(), RankModel { reverted: false, ..m.clone() });
        let refuse = |body: &str| {
            std::fs::write(path(&d), body).unwrap();
            let e = read(&path(&d)).unwrap_err();
            assert!(load(&d).is_none());
            e
        };
        assert!(matches!(refuse("{not json"), RankError::Parse { .. }));
        assert!(matches!(refuse(r#"{"v":1}"#), RankError::Parse { .. }));
        assert!(matches!(refuse(&text.replacen(r#""v":1"#, r#""v":2"#, 1)), RankError::Invalid { why: Unusable::Version { found: 2 }, .. }));
        let mut tampered = m.clone();
        tampered.coef[VECTOR] += 1.0;
        assert!(matches!(refuse(&serde_json::to_string(&tampered).unwrap()), RankError::Invalid { why: Unusable::Hash, .. }));
        let mut torn = m.clone();
        torn.lessons.insert("L1".into(), f64::NAN);
        torn.hash = torn.content_hash();
        // serde writes a non-finite number as null, which no f64 reads.
        assert!(matches!(refuse(&serde_json::to_string(&torn).unwrap()), RankError::Parse { .. }));
        assert_eq!(torn.check(), Err(Unusable::EffectNotFinite { id: "L1".into() }));
        let mut nan = m.clone();
        nan.center[0] = f64::INFINITY;
        assert_eq!(nan.check(), Err(Unusable::NotFinite));
        assert!(matches!(refuse(&text.replacen(r#""ess":"#, r#""ess":1e999,"x":"#, 1)), RankError::Parse { .. }));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn pool_line((session, check, ms): (&str, &str, i64), ids: &[&str], role: &[u8], pi: &[f64], bm25q: &[f64], tokens: Option<&[u32]>, extra: &str) -> String {
        let n = ids.len();
        let mut v = serde_json::json!({
            "v": 1, "check": check, "session": session, "ms": ms, "idx": 0, "line": "a2", "model": "", "prompt_hash": "", "failed": false,
            "budget": 100, "prefix": 1, "s": 0.15, "tau": 1, "k": 1, "n_rem": 1, "pt": 0.5, "moves_from": null,
            "ids": ids, "ver": vec![""; n], "role": role, "pb": vec![serde_json::Value::Null; n], "pi": pi, "bm25q": bm25q,
            "bm25f": vec![serde_json::Value::Null; n], "cos": vec![serde_json::Value::Null; n], "w": vec![1.0; n], "trust": vec![0.5; n],
            "act": vec![0.25; n], "q": vec![0.0; n], "cue": vec![serde_json::Value::Null; n], "mv": vec![serde_json::Value::Null; n],
            "rrf": vec![serde_json::Value::Null; n], "flags": vec![2; n], "grade": vec![0; n]
        });
        if let Some(t) = tokens {
            v["tokens"] = serde_json::json!(t);
        }
        let s = v.to_string();
        if extra.is_empty() { s } else { format!("{},{extra}}}", &s[..s.len() - 1]) }
    }

    /// A changed final verdict labels exactly its (session, check, lesson): not the same lesson at
    /// another check or session, not one a later ignored verdict replaced, not a placebo's, not one
    /// without a check; an unclear verdict after a change leaves the change.
    #[test]
    fn a_changed_verdict_labels_exactly_its_session_check_and_lesson() {
        let d = tmp("join");
        let pools = [
            pool_line(
                ("s1", "c1", 10),
                &["A", "B", "C", "D"],
                &[1, 1, 3, 0],
                &[1.0, 1.0, 0.25, 0.0],
                &[4.0, 2.0, 1.0, 8.0],
                Some(&[30, 40, 50, 60]),
                r#""rank":"today""#,
            ),
            pool_line(("s1", "c2", 20), &["A", "B", "E"], &[1, 1, 2], &[1.0, 1.0, 0.5], &[1.0, 3.0, 0.0], Some(&[30, 40, 50]), ""),
            pool_line(("s2", "c1", 30), &["A"], &[1], &[1.0], &[1.0], None, ""),
            "{broken".to_string(),
        ];
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        let v = |kind: &str, s: &str, c: &str, l: &[&str], channel: &str| {
            serde_json::json!({"kind": kind, "session": s, "check": c, "lessons": l, "channel": channel, "ms": 1, "repo": "r"}).to_string()
        };
        let outcomes = [
            v(crate::outcome::CHANGED, "s1", "c1", &["A", "C"], ""),
            v(crate::outcome::UNCLEAR, "s1", "c1", &["A"], ""),
            v(crate::outcome::CHANGED, "s1", "c2", &["B"], ""),
            v(crate::outcome::IGNORED, "s1", "c2", &["B"], ""),
            v(crate::outcome::CHANGED, "s1", "c2", &["E"], crate::outcome::PLACEBO),
            serde_json::json!({"kind": crate::outcome::CHANGED, "session": "s2", "lessons": ["A"], "ms": 1}).to_string(),
        ];
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        let log = logged(&d, None, None).unwrap();
        assert_eq!(log.sessions, ["s1", "s2"]);
        assert_eq!(log.skipped, 1, "the broken line");
        let (sessions, lessons) = (&log.sessions, &log.lessons);
        let got: Vec<(String, String, String, bool)> = log
            .checks
            .iter()
            .flat_map(|c| c.members.iter().map(move |m| (sessions[c.session as usize].clone(), c.check.clone(), lessons[m.lesson as usize].clone(), m.changed)))
            .filter(|r| r.3)
            .collect();
        let want = [("s1", "c1", "A"), ("s1", "c1", "C")].map(|(s, c, l)| (s.to_string(), c.to_string(), l.to_string(), true));
        assert_eq!(got, want);
        assert_eq!(log.checks[0].rank.as_deref(), Some("today"));
        assert_eq!(log.checks[0].top, score_of(8.0, 1.0, 0.5), "top over every eligible lesson");
        // s2's line has no tokens column and no lessons file: tokens unknown, so no row.
        assert_eq!(log.checks[2].members[0].member.tokens, 0);
        let r = rows(&log, usize::MAX);
        // Shown with a score and tokens: s1/c1 A, B, C (D not shown); s1/c2 A, B (E scores 0).
        assert_eq!((r.shown, r.positives), (5, 2));
        // Weights 1/π over their mean (1, 1, 4, 1, 1 → mean 1.6).
        let w: Vec<f64> = r.obs.iter().map(|o| o.w).collect();
        assert!(w.iter().zip([1.0, 1.0, 4.0, 1.0, 1.0]).all(|(a, b)| (a - b / 1.6).abs() < 1e-12), "{w:?}");
        // Only the checks before `before`, and only the newest session.
        assert_eq!(logged(&d, None, Some(20)).unwrap().checks.len(), 1);
        assert_eq!(logged(&d, Some(1), None).unwrap().sessions, ["s2"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The live features and a logged row's agree: `Member::of` at a check and the same lesson's pool
    /// log columns (at the log's 4 decimals) give the same features.
    #[test]
    fn a_logged_row_reproduces_the_live_features() {
        let mut c = lesson("A", 1, 0.731_234_5, 0.612_345_6);
        c.activation = 0.333_333_3;
        let relevance = 12.345_678_9;
        let score = score_of(relevance, c.weight, c.trust);
        let vector = vec!["A".to_string()];
        let q: HashMap<String, f64> = [("A".to_string(), 0.488)].into();
        let at = CheckAt { early: false, top: 2.0 * score, vector: &vector, q: Some(&q) };
        let live = features(&Member::of(&at, score, &c, 57), at.top).unwrap();
        let r4 = |x: f64| (x * 1e4).round() / 1e4;
        let (w, t) = (r4(c.weight), r4(c.trust));
        let logged = Member { score: score_of(r4(relevance), w, t), w, trust: t, act: r4(c.activation), q: 0.488, vector: true, tokens: 57 };
        let top = score_of(r4(2.0 * relevance), w, t);
        let from_log = features(&logged, top).unwrap();
        for k in 0..K {
            assert!((live[k] - from_log[k]).abs() < 1e-4, "{} {} {}", NAMES[k], live[k], from_log[k]);
        }
    }

    /// The live features and the logged row's agree for a lesson that supersedes another too: its score is
    /// today's, which takes the hidden lesson's word match (conscience.rs `rank_raw_in`), and the pool log
    /// records that relevance (`rel`), not its own word match (`bm25q`), so the training row is the live
    /// key's (pools.rs `Rows::of` on `conscience::rank_raw`'s ranking).
    #[test]
    fn a_logged_row_of_a_successor_reproduces_the_live_features() {
        let mut p = lesson("P", 1, 1.0, NEUTRAL);
        p.question = "Does the parser keep the grammar of the parser?".into();
        let mut s = lesson("S", 2, 0.8, 0.6);
        s.question = "Does the lexer keep its tokens?".into();
        s.supersedes = vec!["P".into()];
        let x = lesson("X", 3, 1.2, NEUTRAL);
        let cs = vec![p, s, x];
        let work = "parser grammar parser lexer q X";
        let raw = conscience::raw(&cs, work);
        let ranked = conscience::rank_raw(&cs, raw.clone(), "");
        let eligible = crate::whole::eligible(&cs, &ranked, "");
        assert!(!eligible.iter().any(|c| c.id == "P"), "the premise: P is hidden behind S");
        let e = crate::whole::explore(eligible, Vec::new, &ranked, usize::MAX / 2, 0.0, 1);
        let at =
            crate::pools::Scored { challenges: &cs, raw: &raw, ranked: &ranked, budget: usize::MAX / 2, cost: &crate::whole::cost, before: Default::default() };
        let rows = crate::pools::Rows::of(&e, at);
        let j = rows.rows.iter().position(|c| c.id == "S").unwrap();
        assert!(rows.rel[j] > rows.bm25q[j], "the successor's relevance is P's word match: {} vs {}", rows.rel[j], rows.bm25q[j]);
        let top = ranked.iter().map(|(s, _)| *s).fold(0.0, f64::max);
        let score = ranked.iter().find(|(_, c)| c.id == "S").map(|(s, _)| *s).unwrap();
        let live_at = CheckAt { early: false, top, vector: &[], q: None };
        let live = features(&Member::of(&live_at, score, &cs[1], 40), top).unwrap();
        let r4 = |x: f64| (x * 1e4).round() / 1e4;
        let (w, t) = (r4(cs[1].weight), r4(cs[1].trust));
        let logged = Member { score: score_of(r4(rows.rel[j]), w, t), w, trust: t, act: 0.0, q: 0.0, vector: false, tokens: 40 };
        let logged_top = rows.rows.iter().zip(&rows.rel).map(|(c, r)| score_of(r4(*r), r4(c.weight), r4(c.trust))).fold(0.0, f64::max);
        let from_log = features(&logged, logged_top).unwrap();
        for k in 0..K {
            assert!((live[k] - from_log[k]).abs() < 1e-3, "{} {} {}", NAMES[k], live[k], from_log[k]);
        }
    }

    /// The anchors keep today's fill: a lesson no later one outscores keeps its score, the hoisted ones
    /// spread evenly between their neighbours, so the anchors never increase. Ratios all 1 give today's
    /// order exactly, ratios within the margins keep it, and a ratio past a margin moves its lesson; on
    /// random orders with hoisted runs too.
    #[test]
    fn anchors_keep_todays_fill_and_spread_the_hoisted() {
        // Today's fill: a head (9, 8), two hoisted vector hits (1, 0.5), the rest ranked (3, 2), then
        // two lessons today does not rank.
        let scores = [9.0, 8.0, 1.0, 0.5, 3.0, 2.0, 0.0, 0.0];
        let a = anchors(&scores);
        let want = [9.0, 8.0, 3.0 + 5.0 * 2.0 / 3.0, 3.0 + 5.0 / 3.0, 3.0, 2.0, 0.0, 0.0];
        assert!(a.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-12), "{a:?}");
        let order = |r: &[f64]| anchored(&scores, |i, _| r[i]).into_iter().map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(order(&[1.0; 8]), (0..8).collect::<Vec<_>>());
        assert_eq!(order(&[1.001, 0.999, 1.001, 0.999, 1.001, 0.999, 5.0, 0.2]), (0..8).collect::<Vec<_>>(), "within the margins");
        assert_eq!(order(&[1.0, 1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 1.0]), [0, 1, 2, 4, 3, 5, 6, 7], "a hoisted hit the evidence demotes");
        assert_eq!(order(&[1.0, 1.0, 1.0, 1.0, 1.0, 4.2, 1.0, 1.0]), [0, 5, 1, 2, 3, 4, 6, 7], "a ranked lesson the evidence promotes");
        let mut rng = Rng::new(11);
        for _ in 0..500 {
            let n = 1 + (rng.next_u64() % 30) as usize;
            let mut s: Vec<f64> = (0..n).map(|_| if rng.unit() < 0.15 { 0.0 } else { (100.0 * rng.unit()).round() / 4.0 }).collect();
            s.sort_by(|a, b| b.total_cmp(a));
            // Hoist a few lessons forward, as a shortlist head does.
            for _ in 0..(rng.next_u64() % 4) {
                let (from, to) = ((rng.next_u64() % n as u64) as usize, (rng.next_u64() % n as u64) as usize);
                let x = s.remove(from.max(to));
                s.insert(from.min(to), x);
            }
            let a = anchors(&s);
            assert!(a.windows(2).all(|w| w[0] >= w[1]) && a.iter().zip(&s).all(|(a, s)| a >= s), "{s:?} {a:?}");
            assert_eq!(anchored(&s, |_, _| 1.0).into_iter().map(|(i, _)| i).collect::<Vec<_>>(), (0..n).collect::<Vec<_>>(), "{s:?}");
        }
    }

    /// A today fill with hoisted vector hits: a head ranked by the score, hits (one scoring 0, one with
    /// a weight of 0) hoisted above lessons that score more, the ranked rest, and a lesson today does not
    /// rank; each with its own weight, trust, tokens, act and q.
    fn hoisted_fill(rng: &mut Rng) -> Vec<(Member, String)> {
        let mut scores: Vec<f64> = (0..12).map(|_| 0.5 + 60.0 * rng.unit()).collect();
        scores.sort_by(|a, b| b.total_cmp(a));
        let mut fill: Vec<f64> = scores[..4].to_vec();
        fill.extend([0.3 * scores[11], 0.0, -1.0]);
        fill.extend(&scores[4..]);
        fill.push(f64::NAN);
        fill.iter()
            .enumerate()
            .map(|(i, &s)| {
                let (w, trust) = if s < 0.0 { (0.0, 0.7) } else { (0.2 + 1.5 * rng.unit(), 0.2 + 0.8 * rng.unit()) };
                let score = if s.is_nan() || s < 0.0 { 0.0 } else { s };
                let member = Member { score, w, trust, act: 0.5, q: 0.25, vector: (4..7).contains(&i), tokens: 20 + (rng.next_u64() % 90) as usize };
                (member, format!("L{i}"))
            })
            .collect()
    }

    /// A model whose key rises with the score alone keeps today's fill exactly, hoisted hits included:
    /// a common slope of 0.3 or 2 on the score's ln terms (`ln_bm25`, `ln_w`, `ln_trust`), any centre
    /// and intercept. The ratio is taken at each lesson's anchor (`RankModel::anchored`), so a hoisted
    /// hit is not boosted or sunk by its own low score: before, the slope 0.3 put the fill [50, 10, a hit
    /// scoring 1, 9.9, 5] in the order [hit, 50, 10, 9.9, 5].
    #[test]
    fn a_common_score_slope_keeps_todays_fill_hoisted_hits_included() {
        let identity = |n: usize| (0..n).collect::<Vec<_>>();
        let order = |m: &RankModel, fill: &[(Member, String)]| -> Vec<usize> {
            let members: Vec<(Member, &str)> = fill.iter().map(|(m, id)| (*m, id.as_str())).collect();
            let top = fill.iter().map(|(m, _)| m.score).fold(0.0, f64::max);
            m.anchored(&members, top).into_iter().map(|(i, _)| i).collect()
        };
        let mut rng = Rng::new(21);
        for beta in [0.3, 2.0] {
            let mut m = RankModel { intercept: -6.1, center: [2.9, -0.3, 0.2, 4.1, 0.4, 0.2, 0.3, 0.1], ..RankModel::prior() };
            for k in [LN_BM25, LN_W, LN_TRUST] {
                m.coef[k] = beta;
            }
            let fill: Vec<(Member, String)> = [50.0, 10.0, 1.0, 9.9, 5.0]
                .iter()
                .enumerate()
                .map(|(i, &score)| (Member { score, w: 1.0, trust: NEUTRAL, act: 0.0, q: 0.0, vector: i == 2, tokens: 40 }, format!("L{i}")))
                .collect();
            assert_eq!(order(&m, &fill), identity(5), "slope {beta}: the reviewers' fill");
            for _ in 0..200 {
                let fill = hoisted_fill(&mut rng);
                assert_eq!(order(&m, &fill), identity(fill.len()), "slope {beta}: {fill:?}");
            }
        }
    }

    /// A model that only moves a centred coefficient every lesson shares (act, all at 0.5, its slope 1
    /// at a centre of 2: each ratio e^−1.5) moves no lesson, a hoisted hit scoring 0 or with a weight of
    /// 0 included: its key is taken at its anchor, not left at a ratio of 1 that the centre puts above or
    /// below every featured lesson. A hit the model favours by its own evidence (vector) still rises.
    #[test]
    fn a_hoisted_hit_without_features_moves_only_by_evidence() {
        let mut rng = Rng::new(22);
        let mut m = RankModel::prior();
        m.coef[ACT] = 1.0;
        m.center[ACT] = 2.0;
        let fill = hoisted_fill(&mut rng);
        let members: Vec<(Member, &str)> = fill.iter().map(|(m, id)| (*m, id.as_str())).collect();
        let top = fill.iter().map(|(m, _)| m.score).fold(0.0, f64::max);
        assert_eq!(m.anchored(&members, top).into_iter().map(|(i, _)| i).collect::<Vec<_>>(), (0..fill.len()).collect::<Vec<_>>());
        m.coef[VECTOR] = 3.0;
        let moved: Vec<usize> = m.anchored(&members, top).into_iter().map(|(i, _)| i).collect();
        assert!(moved.iter().position(|&i| i == 5) < Some(3), "the score-0 hit rises past the head on its vector evidence: {moved:?}");
    }

    /// A row's tick is when its check ran (`Log::slice`), not when its session began: a long session L
    /// (checks at 0, 50, 150 and 200) and a short one S that starts at 100 (checks at 100 and 120). S's
    /// slice is predicted from L's checks before 100 only, and L's later checks age from their own time.
    #[test]
    fn a_long_session_lends_no_later_check_to_a_session_begun_before_it() {
        let check = |session: u32, ms: i64| {
            let member = Member { score: 2.0, w: 1.0, trust: NEUTRAL, act: 0.0, q: 0.0, vector: false, tokens: 30 };
            let m = Logged { lesson: 0, role: 1, pi: 1.0, member, changed: ms % 100 == 0, grade: 0 };
            LoggedCheck {
                session,
                check: format!("c{ms}"),
                ms,
                rank: None,
                top: 2.0,
                budget: 0,
                prefix: 0,
                members: vec![m],
                fill: Vec::new(),
                today: Vec::new(),
                moved: false,
            }
        };
        let log = Log {
            sessions: vec!["L".into(), "S".into()],
            starts: vec![0, 100],
            lessons: vec!["A".into()],
            checks: vec![check(0, 0), check(0, 50), check(1, 100), check(1, 120), check(0, 150), check(0, 200)],
            skipped: 0,
        };
        let r = rows(&log, usize::MAX);
        assert_eq!(r.tick, [0, 0, 1, 1, 1, 1]);
        let s_first = log.slice(&log.checks[2]);
        let trained: Vec<i64> = log.checks.iter().zip(&r.tick).filter(|(_, t)| **t < s_first).map(|(c, _)| c.ms).collect();
        assert_eq!(trained, [0, 50], "no check after S began");
        assert_eq!(Log { starts: Vec::new(), ..log.clone() }.slice(&log.checks[5]), 0, "without starts: the session's place");
    }

    /// A line from before R1 (no `tokens`) is costed at the wording it names (`ver`), not at the lesson's
    /// text now: a lesson reworded since keeps its shown length; a wording no line of the lessons file
    /// holds has no tokens, and the fit counts its shown row as left out.
    #[test]
    fn a_line_before_r1_is_costed_at_the_wording_it_named() {
        let d = tmp("ver");
        let long = format!("Does the parser keep its grammar {}?", "and a much longer wording of the same point ".repeat(8));
        let lines = [
            serde_json::json!({"id": "A", "origin_ms": 1, "version": 1, "question": "Does the parser keep its grammar?"}),
            serde_json::json!({"id": "A", "origin_ms": 1, "version": 2, "question": long}),
            serde_json::json!({"id": "B", "origin_ms": 2, "version": 1, "question": "Is the cache warm?"}),
        ];
        std::fs::write(d.join("lessons.jsonl"), lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        let [a1, a2, b] = lines.map(|l| serde_json::from_value::<Challenge>(l).unwrap());
        let mut line: serde_json::Value =
            serde_json::from_str(&pool_line(("s1", "c1", 10), &["A", "B", "C"], &[1, 1, 1], &[1.0, 1.0, 1.0], &[3.0, 2.0, 1.0], None, "")).unwrap();
        line["ver"] = serde_json::json!([a1.ver(), b.ver(), "C@v1#0000000000000000"]);
        std::fs::write(d.join("pools.jsonl"), format!("{line}\n")).unwrap();
        let log = logged(&d, None, None).unwrap();
        let tokens: Vec<usize> = log.checks[0].members.iter().map(|m| m.member.tokens).collect();
        assert_ne!(crate::whole::cost(&a1), crate::whole::cost(&a2), "the premise: the rewording changed the length");
        assert_eq!(tokens, [crate::whole::cost(&a1), crate::whole::cost(&b), 0]);
        let r = rows(&log, usize::MAX);
        assert_eq!((r.shown, r.untokened), (2, 1));
        assert_eq!(fit_rows(&r).untokened, 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A line from before R1 is costed with the engineer's correction, as the live check's line shows it
    /// (hook.rs `conscience::with_corrections`): without it the readout fits about twice the lessons into
    /// the logged budget (found on the I3 copies, 2026-12-10: 118 against 67 per check).
    #[test]
    fn a_line_before_r1_is_costed_with_its_correction() {
        let d = tmp("said");
        let lesson = serde_json::json!({"id": "A", "origin_ms": 1, "version": 1, "question": "Does the parser keep its grammar?", "episodes": ["e1"]});
        std::fs::write(d.join("lessons.jsonl"), format!("{lesson}\n")).unwrap();
        let said = "keep the grammar in one file and never inline it into the lexer, it broke twice";
        std::fs::write(d.join("episodes.jsonl"), format!("{}\n", serde_json::json!({"id": "e1", "correction": said}))).unwrap();
        let mut a: Challenge = serde_json::from_value(lesson).unwrap();
        let mut line: serde_json::Value = serde_json::from_str(&pool_line(("s1", "c1", 10), &["A"], &[1], &[1.0], &[3.0], None, "")).unwrap();
        line["ver"] = serde_json::json!([a.ver()]);
        std::fs::write(d.join("pools.jsonl"), format!("{line}\n")).unwrap();
        crate::conscience::with_corrections(&d.join("lessons.jsonl"), std::slice::from_mut(&mut a));
        let log = logged(&d, None, None).unwrap();
        assert_eq!(log.checks[0].members[0].member.tokens, crate::whole::cost(&a));
        if crate::whole::line_format() == crate::whole::Line::A2 {
            assert_eq!(a.correction, said, "the premise: the live line carries the correction");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// This process's CPU time, user and system (getrusage(2)): what `fit_benchmark` reports, the CPU
    /// per fixed work, never the wall time (which counts waiting under load).
    pub(crate) fn cpu() -> std::time::Duration {
        // SAFETY: `rusage` holds only integers (`timeval`s and `c_long`s), so all-zero bytes are a valid
        // value.
        let mut u: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: `&mut u` points to a live, writable, correctly sized `rusage` local; getrusage(2) only
        // writes it and keeps no pointer past the call.
        assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) }, 0);
        let tv = |t: libc::timeval| std::time::Duration::new(u64::try_from(t.tv_sec).unwrap(), u32::try_from(t.tv_usec).unwrap() * 1_000);
        tv(u.ru_utime) + tv(u.ru_stime)
    }

    /// The fit's CPU time on a store copy (`BORG_RANK_BENCH_STORE`, a directory with pools.jsonl,
    /// outcomes.jsonl and lessons.jsonl), `BORG_RANK_BENCH_ITERS` fits (default 1), `BORG_RANK_BENCH_NEG`
    /// the negatives' target (default `NEG_TARGET`): the read, the rows and the fit apart, each the
    /// process's CPU time over it (`cpu`). Run alone, on one core: `taskset -c 3 cargo test -p borg-ai
    /// --lib rank::tests::fit_benchmark -- --ignored --nocapture --test-threads 1`.
    #[test]
    #[ignore = "a benchmark on a store copy"]
    fn fit_benchmark() {
        let Some(home) = std::env::var_os("BORG_RANK_BENCH_STORE").map(PathBuf::from) else { return };
        let iters: usize = std::env::var("BORG_RANK_BENCH_ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        let target: usize = std::env::var("BORG_RANK_BENCH_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(NEG_TARGET);
        for _ in 0..iters {
            let start = cpu();
            let log = logged(&home, Some(crate::select::policy::FIT_SESSIONS), None).unwrap();
            let read = cpu();
            let r = rows(&log, target);
            let built = cpu();
            let m = fit_rows(&r);
            let done = cpu();
            println!(
                "cpu: read {:?} rows {:?} fit {:?}; sessions {} checks {} shown {} rows {} positives {} neg_rate {:.4} ess {:.0} half_life {:?} converged {} today {} moved {} spread {:.3}",
                read.saturating_sub(start),
                built.saturating_sub(read),
                done.saturating_sub(built),
                m.sessions,
                log.checks.len(),
                m.shown,
                m.rows,
                m.positives,
                m.neg_rate,
                m.ess,
                m.half_life,
                m.converged,
                m.is_prior(),
                m.moved(),
                m.spread
            );
        }
    }
}
