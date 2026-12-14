//! `borg debug ope --store DIR`: the learned ranking's value off-policy, at 0 tokens (Slice R1): a port
//! of the importance report's Slice I3 estimator (eval/importance/importance.py `i3_check_sets`,
//! `greedy_fill`, `chances`, `ipw_check`, `i3_estimates`, `session_sums_ci`, `kish`). Reports, never
//! changes a ranking.
//!
//! **Which checks.** Every pool check of a store (pools.rs, read by rank.rs `logged`) in [since,
//! until), not failed, whose remainder is not empty: more eligible lessons than the prefix took. Only
//! there do the random boundary and tail draws (whole.rs `explore`) show lessons past the prefix, so
//! only there can an order other than the logged one be valued. The rest are counted.
//!
//! **The targets** (`TARGETS`, `sets`, the one place they are computed). Each fills the check's logged
//! budget B skip-greedy (whole.rs `select_filled`: each lesson in its order taken while it still fits)
//! over the eligible lessons it can value, those with a chance π > 0 and known tokens:
//! - `logged`: the order that filled the pool, today's or a model's (`LoggedCheck::rank`), as the fill
//!   met the lessons (rank.rs `LoggedCheck::fill_order`: pools.rs `fill`, rebuilt for a line without
//!   it), never the line's `ids` order, which is the prefix then what it dropped;
//! - `today`: today's fill order (rank.rs `LoggedCheck::today_order`: the fill order under today's
//!   order, the logged places under a learned one), its shortlist head (BM25's top 30, then the vector
//!   hits) first, as the hook fills it; so logged and today are one set at a check today's order filled;
//! - `learned`: today's fill order re-sorted by the model as the hook does it (rank.rs `anchored`, the
//!   model's `ratio`), so at the prior it is `today` exactly.
//!
//! **The value** of a target at a check: Σ Y/π over its lessons that were shown, Y 1 when the lesson's
//! final verdict at (session, check, lesson) is a change (rank.rs `logged`), π its logged chance to be
//! shown (1 in the prefix). Each lesson is shown with chance π, so the sum is unbiased for the changes
//! the target's lessons bring when shown, provided one lesson's verdict does not depend on which others
//! were shown with it. The mean over the checks is changes per check.
//!
//! **The differences** learned − today and logged − today, the mean over the checks, with a 95%
//! interval from a session bootstrap (wording_replay.rs `bootstrap_with`: `RESAMPLES`, `SEED`, one
//! stratum per store); beside them each target's Kish effective sample size over the weights 1/π of
//! its shown randomised lessons (boundary and tail) and the checks where learned's set differs from
//! today's.
//!
//! **The model** per store: a file (`--model`), one fit on the store's checks before a cutoff
//! (`--fit-before MS`, rank.rs `fit`; the checks valued start there), else the store's own
//! (`rank-model.json`; the checks valued start after the newest one its fit read, `trained_ms`, so no
//! model is valued on the verdicts it was fit to), else the prior (today's order: learned equals today).
//! A `--model` file is valued wherever asked: the readout says so ("file: out of sample only if fit
//! before --since").
//!
//! **The monitor** (`monitor`, at every refit, rank.rs `refit`): logged − today over the checks the
//! refit read that a learned order filled, and only those. Model-free: the order that filled each pool
//! against today's, valued on the same draws; `borg status` and the web's Conscience tab show it, and
//! an interval below 0 from enough sessions reverts the store to today's order (rank.rs `reverts`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::pools::{BOUNDARY, NOT_SHOWN, TAIL};
use crate::rank::{self, LoggedCheck, RankError, RankModel};
use crate::wording_replay::{RESAMPLES, bootstrap_with};

/// The targets, in the order of every per-target array here.
pub const TARGETS: [&str; 3] = ["logged", "today", "learned"];
pub(crate) const LOGGED: usize = 0;
pub(crate) const TODAY: usize = 1;
const LEARNED: usize = 2;

/// Where a store's learned target comes from (module doc).
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// The store's own `rank-model.json` on the checks after its fit's newest (`trained_ms`), else the
    /// prior.
    Stored,
    /// A model file (rank.rs `read`).
    File(PathBuf),
    /// Fit on the store's checks before this epoch ms (rank.rs `fit`); the checks valued start there.
    FitBefore(i64),
}

/// One store to value: its directory, the checks' range [since, until) in epoch ms (None: open), the
/// model.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub home: PathBuf,
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub model: Source,
}

/// A target's sums at one check (`ipw`): Σ Y/π and Σ 1/π over its shown lessons, and its lessons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Sums {
    pub y: f64,
    pub sw: f64,
    pub n: u32,
}

/// One valued check: its store (an index into `Summary::stores`), session, check id, ms, the order
/// that filled it (pools.rs `rank`), and each target's sums (`TARGETS`' order).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckValue {
    pub store: usize,
    pub session: String,
    pub check: String,
    pub ms: i64,
    pub rank: Option<String>,
    pub sums: [Sums; 3],
}

/// The learned target's model as used: where it came from ("file", "fit", "stored" or "prior"), its
/// hash, whether its order is today's (rank.rs `RankModel::is_prior`: learned equals today), whether
/// the hooks fill the pools in it (rank.rs `RankModel::in_use`: false when reverted), its half-life,
/// sessions and positives (rank.rs `RankModel`), and the cutoff it was fit before.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelInfo {
    pub source: &'static str,
    pub hash: String,
    pub today: bool,
    pub in_use: bool,
    pub half_life: Option<u32>,
    pub sessions: u32,
    pub positives: u32,
    pub fit_before: Option<i64>,
    /// The newest check its fit read (rank.rs `RankModel::trained_ms`; 0 for the prior).
    pub trained_ms: i64,
}

/// One store's readout: what was valued, what was left out, each target's mean value per check
/// (`TARGETS`' order; 0 without checks).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoreValue {
    pub home: String,
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub model: ModelInfo,
    /// The checks valued and their sessions; the checks in range whose pool fit (no remainder).
    pub checks: u32,
    pub sessions: u32,
    pub without_remainder: u32,
    /// Lessons of the valued checks no target can take (π 0 or unknown tokens), and of those the shown.
    pub without_support: u32,
    pub shown_without_support: u32,
    /// The valued checks by the order that filled them ("today", a model's hash, "-" before R1).
    pub by_rank: BTreeMap<String, u32>,
    /// The valued checks where learned's set is not today's.
    pub learned_differs: u32,
    pub means: [f64; 3],
}

/// A difference of mean values per check with its 95% session-bootstrap interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Diff {
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
}

/// Kish's effective sample size of a target's shown randomised lessons' weights 1/π, and their count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Ess {
    pub randomised: f64,
    pub members: u32,
}

/// The readout over the stores (module doc): per store, pooled, the differences (None without a
/// valued check), each target's ESS, the bootstrap's resamples and every valued check.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub stores: Vec<StoreValue>,
    pub checks: u32,
    pub sessions: u32,
    pub means: [f64; 3],
    pub learned_minus_today: Option<Diff>,
    pub logged_minus_today: Option<Diff>,
    pub ess: [Ess; 3],
    pub resamples: usize,
    pub per_check: Vec<CheckValue>,
}

/// The lessons `order` takes skip-greedy within `budget`: each in turn while its `cost` still fits.
/// O(n).
fn greedy(order: impl IntoIterator<Item = usize>, cost: &[usize], budget: usize) -> Vec<usize> {
    let mut left = budget;
    let mut taken = Vec::new();
    for i in order {
        let c = cost.get(i).copied().unwrap_or(usize::MAX);
        if c <= left {
            left -= c;
            taken.push(i);
        }
    }
    taken
}

/// Whether a target can take lesson `m` of a check: π > 0 and known tokens.
fn supported(m: &rank::Logged) -> bool {
    m.pi > 0.0 && m.member.tokens > 0
}

/// Each target's lessons at check `c` (module doc; `TARGETS`' order), indices into `c.members` in take
/// order; `lessons` names them (rank.rs `Log::lessons`). Reads no verdict. O(n log n).
#[must_use]
pub fn sets(c: &LoggedCheck, lessons: &[String], model: &RankModel) -> [Vec<usize>; 3] {
    let ok = |i: &usize| supported(&c.members[*i]);
    let cost: Vec<usize> = c.members.iter().map(|m| m.member.tokens).collect();
    let today = c.today_order();
    let members: Vec<(rank::Member, &str)> = today
        .iter()
        .map(|&i| {
            let m = &c.members[i];
            (m.member, lessons.get(m.lesson as usize).map_or("", String::as_str))
        })
        .collect();
    let learned: Vec<usize> = model.anchored(&members, c.top).into_iter().map(|(p, _)| today[p]).filter(ok).collect();
    let today: Vec<usize> = today.into_iter().filter(ok).collect();
    let logged: Vec<usize> = c.fill_order().into_iter().filter(ok).collect();
    [greedy(logged, &cost, c.budget), greedy(today, &cost, c.budget), greedy(learned, &cost, c.budget)]
}

/// A target's sums at check `c` over its lessons `set` (`ipw_check`), and the weights 1/π of its shown
/// randomised lessons. O(|set|).
pub(crate) fn ipw(c: &LoggedCheck, set: &[usize]) -> (Sums, Vec<f64>) {
    let mut s = Sums { n: set.len() as u32, ..Sums::default() };
    let mut randomised = Vec::new();
    for m in set.iter().filter_map(|&i| c.members.get(i)).filter(|m| m.role != NOT_SHOWN) {
        let w = 1.0 / m.pi;
        s.y += f64::from(u8::from(m.changed)) * w;
        s.sw += w;
        if m.role == BOUNDARY || m.role == TAIL {
            randomised.push(w);
        }
    }
    (s, randomised)
}

/// The model `spec` names for its store, with how it was obtained.
///
/// # Errors
///
/// As rank.rs `read` for a file or the stored one (a missing stored one is the prior), `fit` for a
/// cutoff.
fn model_of(spec: &Spec) -> Result<(RankModel, ModelInfo), RankError> {
    let (m, source, fit_before) = match &spec.model {
        Source::File(p) => (rank::read(p)?, "file", None),
        Source::FitBefore(ms) => (rank::fit(&spec.home, Some(*ms))?, "fit", Some(*ms)),
        Source::Stored => match rank::stored(&spec.home)? {
            Some(m) => (m, "stored", None),
            None => (RankModel::prior(), "prior", None),
        },
    };
    let info = ModelInfo::of(&m, source, fit_before);
    Ok((m, info))
}

impl ModelInfo {
    /// What the readout says of the model `m`, obtained from `source`, fit before `fit_before`.
    fn of(m: &RankModel, source: &'static str, fit_before: Option<i64>) -> ModelInfo {
        ModelInfo {
            source,
            hash: m.hash.clone(),
            today: m.is_prior(),
            in_use: m.in_use(),
            half_life: m.half_life,
            sessions: m.sessions,
            positives: m.positives,
            fit_before,
            trained_ms: m.trained_ms,
        }
    }
}

/// The checks' range of `spec` under its `model`: [since, until), since at least the fit's cutoff
/// (`--fit-before`) or after the stored model's newest training check (`trained_ms`), so no check a fit
/// read is valued.
fn range(spec: &Spec, model: &ModelInfo) -> (Option<i64>, Option<i64>) {
    let after = |ms: i64| Some(spec.since.map_or(ms, |s| s.max(ms)));
    let since = match (&spec.model, model.source) {
        (Source::FitBefore(ms), _) => after(*ms),
        (Source::Stored, "stored") => after(model.trained_ms.saturating_add(1)),
        _ => spec.since,
    };
    (since, spec.until)
}

/// Per-target running state over the stores: the randomised weights for the ESS.
#[derive(Default)]
struct Pool {
    per_check: Vec<CheckValue>,
    randomised: [Vec<f64>; 3],
    /// Per store, per session in session order: (Σ learned − today, Σ logged − today, checks).
    strata: Vec<Vec<(f64, f64, f64)>>,
}

/// Values the store `spec` into `pool` (module doc). O(file + checks × n log n).
fn store(spec: &Spec, at: usize, pool: &mut Pool) -> Result<StoreValue, RankError> {
    let (model, info) = model_of(spec)?;
    let (since, until) = range(spec, &info);
    let log = rank::logged(&spec.home, None, until)?;
    Ok(value_log(&log, &model, StoreValue::new(spec.home.display().to_string(), since, until, info), at, pool, |_| true))
}

impl StoreValue {
    /// A store's readout before any check is valued.
    fn new(home: String, since: Option<i64>, until: Option<i64>, model: ModelInfo) -> StoreValue {
        StoreValue {
            home,
            since,
            until,
            model,
            checks: 0,
            sessions: 0,
            without_remainder: 0,
            without_support: 0,
            shown_without_support: 0,
            by_rank: BTreeMap::new(),
            learned_differs: 0,
            means: [0.0; 3],
        }
    }
}

/// Values the checks of `log` in `v`'s range that `keep` takes under `model` into `v` and `pool` (store
/// number `at`). O(checks × n log n).
fn value_log(log: &rank::Log, model: &RankModel, mut v: StoreValue, at: usize, pool: &mut Pool, keep: impl Fn(&rank::LoggedCheck) -> bool) -> StoreValue {
    let since = v.since;
    let mut sessions: BTreeMap<u32, (f64, f64, f64)> = BTreeMap::new();
    let mut totals = [0.0; 3];
    for c in log.checks.iter().filter(|c| since.is_none_or(|s| c.ms >= s) && keep(c)) {
        if c.members.len() <= c.prefix {
            v.without_remainder += 1;
            continue;
        }
        let unsupported = c.members.iter().filter(|m| !supported(m));
        v.without_support += unsupported.clone().count() as u32;
        v.shown_without_support += unsupported.filter(|m| m.role != NOT_SHOWN).count() as u32;
        let sets = sets(c, &log.lessons, model);
        let mut sums = [Sums::default(); 3];
        for t in 0..3 {
            let (s, w) = ipw(c, &sets[t]);
            sums[t] = s;
            totals[t] += s.y;
            pool.randomised[t].extend(w);
        }
        let mut learned = sets[LEARNED].clone();
        let mut today = sets[TODAY].clone();
        learned.sort_unstable();
        today.sort_unstable();
        v.learned_differs += u32::from(learned != today);
        v.checks += 1;
        *v.by_rank.entry(c.rank.clone().unwrap_or_else(|| "-".into())).or_default() += 1;
        let e = sessions.entry(c.session).or_default();
        e.0 += sums[LEARNED].y - sums[TODAY].y;
        e.1 += sums[LOGGED].y - sums[TODAY].y;
        e.2 += 1.0;
        let session = log.sessions.get(c.session as usize).cloned().unwrap_or_default();
        pool.per_check.push(CheckValue { store: at, session, check: c.check.clone(), ms: c.ms, rank: c.rank.clone(), sums });
    }
    v.sessions = sessions.len() as u32;
    if v.checks > 0 {
        v.means = totals.map(|t| t / f64::from(v.checks));
    }
    pool.strata.push(sessions.into_values().collect());
    v
}

/// The readout over `specs` (module doc), its intervals from `resamples` bootstrap resamples.
///
/// # Errors
///
/// `RankError` when a store's pool log or outcomes cannot be read, or its model file cannot be used.
pub fn summary(specs: &[Spec], resamples: usize) -> Result<Summary, RankError> {
    let mut pool = Pool::default();
    let mut stores = Vec::with_capacity(specs.len());
    for (at, spec) in specs.iter().enumerate() {
        stores.push(store(spec, at, &mut pool)?);
    }
    Ok(summarize(stores, pool, resamples))
}

/// The readout of the valued `stores` and their `pool`, its intervals from `resamples` resamples.
fn summarize(stores: Vec<StoreValue>, pool: Pool, resamples: usize) -> Summary {
    let checks: u32 = stores.iter().map(|s| s.checks).sum();
    let mut means = [0.0; 3];
    if checks > 0 {
        for (t, mean) in means.iter_mut().enumerate() {
            *mean = pool.per_check.iter().map(|c| c.sums[t].y).sum::<f64>() / f64::from(checks);
        }
    }
    let diff = |pick: fn(&(f64, f64, f64)) -> f64, t: usize| -> Option<Diff> {
        (checks > 0).then(|| {
            let strata: Vec<Vec<(f64, f64)>> = pool.strata.iter().map(|s| s.iter().map(|e| (pick(e), e.2)).collect()).collect();
            let (lo, hi) = bootstrap_with(&strata, resamples);
            Diff { mean: means[t] - means[TODAY], lo, hi }
        })
    };
    Summary {
        checks,
        sessions: stores.iter().map(|s| s.sessions).sum(),
        means,
        learned_minus_today: diff(|e| e.0, LEARNED),
        logged_minus_today: diff(|e| e.1, LOGGED),
        ess: pool.randomised.each_ref().map(|w| Ess { randomised: rank::kish(w.iter().copied()), members: w.len() as u32 }),
        resamples,
        per_check: pool.per_check,
        stores,
    }
}

/// Whether a learned order filled the check `c` (pools.rs `learned_rank`): the checks the monitor
/// values.
pub(crate) fn learned_filled(c: &rank::LoggedCheck) -> bool {
    c.rank.as_deref().is_some_and(crate::pools::learned_rank)
}

/// The monitor of a store's pool log `log` (module doc): logged − today in changes per check with its
/// 95% interval (`RESAMPLES` resamples, as the readout: the interval decides a revert, rank.rs
/// `reverts`; O(`RESAMPLES` × checks), milliseconds at the refit), over the checks a learned order
/// filled (`learned_filled`) and nothing else, so a reverted store's checks, which today's order fills,
/// never dilute the evidence against it; None before one did. `differed` counts the sessions whose
/// difference is not 0 (rank.rs `REVERT_SESSIONS`). Model-free: the learned target is the prior's. Read
/// at every refit (rank.rs `refit`, over the checks it fit on, one read of the log), shown by `borg
/// status` and the web's Conscience tab, never computed there. O(checks × n log n).
#[must_use]
pub fn monitor(log: &rank::Log) -> Option<rank::Monitor> {
    monitor_from(log, 0)
}

/// `monitor` over the checks of the sessions from `first` on (an index into `Log::sessions`, oldest
/// first): the refit's window (its newest `FIT_SESSIONS` sessions) read out of a log of every session,
/// so the web's ranking view (rank_view.rs) shows the refit's very measure from its one read of the
/// whole log. O(checks × n log n).
#[must_use]
pub(crate) fn monitor_from(log: &rank::Log, first: u32) -> Option<rank::Monitor> {
    let keep = |c: &rank::LoggedCheck| c.session >= first && learned_filled(c);
    let since = log.checks.iter().filter(|c| keep(c)).map(|c| c.ms).min()?;
    let prior = RankModel::prior();
    let info = ModelInfo::of(&prior, "prior", None);
    let mut pool = Pool::default();
    let v = value_log(log, &prior, StoreValue::new(String::new(), Some(since), None, info), 0, &mut pool, keep);
    let differed = pool.strata.iter().flatten().filter(|e| e.1 != 0.0).count() as u32;
    let s = summarize(vec![v], pool, RESAMPLES);
    let d = s.logged_minus_today?;
    Some(rank::Monitor { since_ms: since, checks: s.checks, sessions: s.sessions, differed, mean: d.mean, lo: d.lo, hi: d.hi })
}

/// Options as `main` reads them, before or after a `--store`.
#[derive(Debug, Clone, Default, PartialEq)]
struct Opts {
    since: Option<i64>,
    until: Option<i64>,
    model: Option<String>,
    fit_before: Option<i64>,
}

/// A usage problem of `borg debug ope` (`parse`).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
enum Usage {
    #[error("{0} needs a value")]
    NeedsValue(String),
    #[error("{option} takes epoch ms, not {value}")]
    NotMs { option: String, value: String },
    #[error("{0} given twice for one store")]
    Twice(String),
    #[error("unknown option {0}")]
    Unknown(String),
    #[error("no --store")]
    NoStore,
    #[error("{0}: --model and --fit-before exclude each other")]
    Exclusive(String),
    #[error("{0}: --since before --fit-before would value checks the fit read")]
    SinceBeforeFit(String),
}

/// The stores and `--json` of `args` (`main`): options before the first `--store` apply to every store,
/// after one to that store, in place of the former. The model's source (`--model` or `--fit-before`) is
/// one option: a store that names either takes neither global one.
fn parse(args: &[&str]) -> Result<(Vec<Spec>, bool), Usage> {
    let mut json = false;
    let mut all = Opts::default();
    let mut stores: Vec<(String, Opts)> = Vec::new();
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        if a == "--json" {
            json = true;
            continue;
        }
        let value = it.next().copied().ok_or_else(|| Usage::NeedsValue(a.into()))?;
        let o = stores.last_mut().map_or(&mut all, |s| &mut s.1);
        let ms = || value.parse::<i64>().map_err(|_| Usage::NotMs { option: a.into(), value: value.into() });
        match a {
            "--store" => stores.push((value.to_string(), Opts::default())),
            "--since" if o.since.is_none() => o.since = Some(ms()?),
            "--until" if o.until.is_none() => o.until = Some(ms()?),
            "--fit-before" if o.fit_before.is_none() => o.fit_before = Some(ms()?),
            "--model" if o.model.is_none() => o.model = Some(value.to_string()),
            "--since" | "--until" | "--fit-before" | "--model" => return Err(Usage::Twice(a.into())),
            _ => return Err(Usage::Unknown(a.into())),
        }
    }
    if stores.is_empty() {
        return Err(Usage::NoStore);
    }
    let specs = stores
        .into_iter()
        .map(|(home, o)| {
            let since = o.since.or(all.since);
            let (model, fit) = if o.model.is_some() || o.fit_before.is_some() { (o.model, o.fit_before) } else { (all.model.clone(), all.fit_before) };
            let model = match (model, fit) {
                (Some(_), Some(_)) => return Err(Usage::Exclusive(home)),
                (Some(f), None) => Source::File(f.into()),
                (None, Some(ms)) if since.is_some_and(|s| s < ms) => return Err(Usage::SinceBeforeFit(home)),
                (None, Some(ms)) => Source::FitBefore(ms),
                (None, None) => Source::Stored,
            };
            Ok(Spec { home: home.into(), since, until: o.until.or(all.until), model })
        })
        .collect::<Result<Vec<Spec>, Usage>>()?;
    Ok((specs, json))
}

/// A signed number at 3 decimals.
fn signed(x: f64) -> String {
    format!("{x:+.3}")
}

/// The readout as text.
fn render(s: &Summary) -> String {
    let mut out = format!(
        "ranking value off-policy: {} checks with a remainder in {} sessions; IPW changes per check, 95% session bootstrap ({} resamples)\n",
        s.checks, s.sessions, s.resamples
    );
    for v in &s.stores {
        let m = &v.model;
        let half = m.half_life.map_or("none".into(), |h| h.to_string());
        let order = match (m.today, m.in_use) {
            (true, _) => "today's order".to_string(),
            (false, true) => format!("learned, half-life {half}"),
            (false, false) => format!("learned, half-life {half}, reverted: the hooks fill today's order"),
        };
        // Whether learned is valued out of sample (module doc, `range`).
        let sample = match (m.source, m.fit_before) {
            (_, Some(ms)) => format!("out of sample: fit before {ms}, valued from there"),
            ("stored", None) => format!("out of sample: valued after its fit's newest check ({})", m.trained_ms),
            ("file", None) => "a model file: in sample on any valued check its fit read".into(),
            _ => "learned is today's".into(),
        };
        let by: Vec<String> = v.by_rank.iter().map(|(r, n)| format!("{r} {n}")).collect();
        out.push_str(&format!(
            "{}: model {} ({}, {order}; {sample}); {} checks, {} sessions, {} without a remainder; filled by {}; learned differs from today at {}\n",
            v.home,
            m.hash,
            m.source,
            v.checks,
            v.sessions,
            v.without_remainder,
            if by.is_empty() { "-".into() } else { by.join(", ") },
            v.learned_differs
        ));
        out.push_str(&format!("  logged {:.3}  today {:.3}  learned {:.3}\n", v.means[LOGGED], v.means[TODAY], v.means[LEARNED]));
    }
    out.push_str(&format!("pooled: logged {:.3}  today {:.3}  learned {:.3}\n", s.means[LOGGED], s.means[TODAY], s.means[LEARNED]));
    for (name, d) in [("learned - today", s.learned_minus_today), ("logged - today", s.logged_minus_today)] {
        match d {
            Some(d) => out.push_str(&format!("{name}: {} [{}, {}]\n", signed(d.mean), signed(d.lo), signed(d.hi))),
            None => out.push_str(&format!("{name}: no check\n")),
        }
    }
    let ess: Vec<String> = TARGETS.iter().zip(&s.ess).map(|(t, e)| format!("{t} {:.1} of {}", e.randomised, e.members)).collect();
    out.push_str(&format!("ESS of the randomised shown lessons: {}\n", ess.join(", ")));
    out
}

/// `borg debug ope --store DIR [--store DIR ...] [--since MS] [--until MS] [--model FILE | --fit-before
/// MS] [--json]` (module doc). Exits 0 with the readout, 1 when a store or model cannot be read, 2 for
/// a usage error.
pub fn main(args: &[&str]) -> i32 {
    let (specs, json) = match parse(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("borg debug ope: {e}");
            eprintln!("usage: borg debug ope --store DIR [--store DIR ...] [--since MS] [--until MS] [--model FILE | --fit-before MS] [--json]");
            return 2;
        }
    };
    match summary(&specs, RESAMPLES) {
        Ok(s) if json => {
            println!("{}", serde_json::json!({ "route": "borg debug ope --store", "summary": s }));
            0
        }
        Ok(s) => {
            print!("{}", render(&s));
            0
        }
        Err(e) => {
            eprintln!("borg debug ope: {e}");
            1
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Not production code: tests may unwrap, expect and panic (docs/design/errors.md).
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::memory::Rng;
    use crate::rank::{Logged, Member};

    pub(crate) fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-rank-ope-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The skip-greedy fill, as importance.py's `greedy_fill` self-test: a lesson that no longer fits
    /// is skipped and a later cheaper one still taken.
    #[test]
    fn the_fill_skips_what_does_not_fit_and_takes_what_still_does() {
        let cost = [5, 4, 3, 1, 9];
        assert_eq!(greedy([0, 1, 2, 3], &cost, 8), [0, 2]);
        assert_eq!(greedy([0, 1, 2, 3], &cost, 9), [0, 1]);
        assert_eq!(greedy([4, 0], &cost, 5), [0]);
    }

    /// A pool line with the columns rank.rs `logged` reads.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn line(
        session: &str,
        check: &str,
        ms: i64,
        budget: usize,
        prefix: usize,
        ids: &[&str],
        role: &[u8],
        pi: &[f64],
        bm25q: &[f64],
        flags: &[u8],
        tokens: &[u32],
        rank: &str,
    ) -> String {
        let n = ids.len();
        let mut v = serde_json::json!({
            "v": 1, "check": check, "session": session, "ms": ms, "idx": 0, "line": "a2", "model": "", "prompt_hash": "", "failed": false,
            "budget": budget, "prefix": prefix, "s": 0.15, "tau": 1, "k": 1, "n_rem": n - prefix, "pt": 0.5, "moves_from": null,
            "ids": ids, "ver": vec![""; n], "role": role, "pb": vec![serde_json::Value::Null; n], "pi": pi, "bm25q": bm25q,
            "bm25f": vec![serde_json::Value::Null; n], "cos": vec![serde_json::Value::Null; n], "w": vec![1.0; n], "trust": vec![0.5; n],
            "act": vec![0.0; n], "q": vec![0.0; n], "cue": vec![serde_json::Value::Null; n], "mv": vec![serde_json::Value::Null; n],
            "rrf": vec![serde_json::Value::Null; n], "flags": flags, "grade": vec![0; n], "tokens": tokens
        });
        if !rank.is_empty() {
            v["rank"] = rank.into();
        }
        v.to_string()
    }

    pub(crate) fn changed(session: &str, check: &str, lessons: &[&str]) -> String {
        serde_json::json!({"kind": crate::outcome::CHANGED, "session": session, "check": check, "lessons": lessons, "ms": 1, "repo": "r"}).to_string()
    }

    /// `hand_store`'s c1 at (`session`, `check`, `ms`): a check the learned order m1 filled, its logged
    /// set 3 changes per check below today's when C, E and B changed there.
    pub(crate) fn learned_line(session: &str, check: &str, ms: i64) -> String {
        let mut c: serde_json::Value = serde_json::from_str(&line(
            session,
            check,
            ms,
            100,
            2,
            &["E", "A", "C", "B", "D", "F"],
            &[1, 1, 2, 3, 0, 0],
            &[1.0, 1.0, 0.5, 0.25, 0.4, 0.0],
            &[1.0, 9.0, 6.0, 8.0, 5.0, 4.0],
            &[2, 0, 0, 0, 0, 0],
            &[35, 40, 50, 30, 30, 60],
            "m1",
        ))
        .unwrap();
        c["today"] = serde_json::json!([2, 0, 3, 1, 4, 5]);
        c["fill"] = serde_json::json!([0, 1, 2, 3, 4, 5]);
        c.to_string()
    }

    /// A model that puts lesson C first: today's coefficients, C's effect + 10.
    pub(crate) fn c_first() -> RankModel {
        let mut m = RankModel { lessons: [("C".to_string(), 10.0)].into(), ..RankModel::prior() };
        m.hash = m.content_hash();
        m
    }

    /// A small store: check c1 (session s1, ms 100) a learned order filled, its fill order E A | C B D F
    /// (E, A the prefix; C a boundary draw, B a tail draw, D and F not shown, F at π 0), today's fill
    /// order A B E C D F (the logged places: E, a vector hit, hoisted into today's head above C and D);
    /// scores ∝ bm25q A 9, B 8, C 6, D 5, F 4, E 1; tokens E 35, A 40, C 50, B 30, D 30, F 60. c2 (s1,
    /// ms 200) whose pool fit; c3 (s2, ms 300, a line before R1) A | C; the same at ms 900 (c4) and a
    /// failed one. Changed: c1's C, E and B, c3's C.
    fn hand_store(tag: &str) -> PathBuf {
        let d = tmp(tag);
        let c1 = learned_line("s1", "c1", 100);
        let c2 = line("s1", "c2", 200, 100, 2, &["A", "B"], &[1, 1], &[1.0, 1.0], &[1.0, 1.0], &[0, 0], &[10, 10], "today");
        let c3 = line("s2", "c3", 300, 100, 1, &["A", "C"], &[1, 3], &[1.0, 0.5], &[1.0, 2.0], &[0, 0], &[60, 60], "");
        let late = line("s2", "c4", 900, 100, 1, &["A", "C"], &[1, 3], &[1.0, 0.5], &[1.0, 2.0], &[0, 0], &[60, 60], "");
        let mut failed: serde_json::Value = serde_json::from_str(&c3).unwrap();
        failed["failed"] = true.into();
        failed["check"] = "c5".into();
        std::fs::write(d.join("pools.jsonl"), [c1, c2, c3, late, failed.to_string()].join("\n") + "\n").unwrap();
        let outcomes = [changed("s1", "c1", &["C", "E", "B"]), changed("s2", "c3", &["C"])];
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        d
    }

    /// Hand-computed targets and sums: the fill order, today's fill order (the logged places under a
    /// learned order, the fill order itself under today's) and the model's anchored order each fill
    /// B = 100 skip-greedy over the lessons with π > 0 and tokens; the value sums Y/π over the shown ones;
    /// a check whose pool fit, a failed one and one outside the range are left out.
    #[test]
    fn each_target_fills_the_budget_in_its_order_and_sums_y_over_pi() {
        let d = hand_store("hand");
        let model = d.join("model.json");
        std::fs::write(&model, serde_json::to_string(&c_first()).unwrap()).unwrap();
        let spec = Spec { home: d.clone(), since: None, until: Some(900), model: Source::File(model) };
        let s = summary(&[spec], 200).unwrap();
        assert_eq!((s.checks, s.sessions, s.stores[0].without_remainder), (2, 2, 1));
        assert_eq!((s.stores[0].without_support, s.stores[0].shown_without_support), (1, 0), "F: π 0, not shown");
        let c1 = &s.per_check[0];
        // logged E A C B D: E 35, A 40 (75), C no, B no (105), D no → {E, A}: E 1.
        // today A B E C D: A 40, B 30 (70), E no, C no, D 30 (100) → {A, B, D}: B 1/0.25 = 4 (D not shown).
        // learned: C first (its effect), then today's: C 50, A 40 (90), B, E, D no → {C, A}: C 1/0.5 = 2.
        assert_eq!(c1.sums[LOGGED], Sums { y: 1.0, sw: 2.0, n: 2 });
        assert_eq!(c1.sums[TODAY], Sums { y: 4.0, sw: 5.0, n: 3 });
        assert_eq!(c1.sums[LEARNED], Sums { y: 2.0, sw: 3.0, n: 2 });
        // c3: the budget takes one of the two 60-token lessons: logged and today A (0), learned C (2).
        let c3 = &s.per_check[1];
        assert_eq!([c3.sums[LOGGED].y, c3.sums[TODAY].y, c3.sums[LEARNED].y], [0.0, 0.0, 2.0]);
        assert_eq!(s.means, [0.5, 2.0, 2.0]);
        let d1 = s.learned_minus_today.unwrap();
        assert_eq!(d1.mean, 0.0);
        assert!(d1.lo <= d1.mean && d1.mean <= d1.hi);
        assert_eq!(s.stores[0].learned_differs, 2);
        assert_eq!(s.stores[0].by_rank, BTreeMap::from([("-".to_string(), 1), ("m1".to_string(), 1)]));
        // Randomised shown: logged none; today c1's B (4); learned c1's C (2) and c3's C (2).
        assert_eq!(s.ess[LOGGED], Ess { randomised: 0.0, members: 0 });
        assert_eq!(s.ess[TODAY], Ess { randomised: 1.0, members: 1 });
        assert_eq!(s.ess[LEARNED], Ess { randomised: 2.0, members: 2 });
        // --since leaves s1 out; the readout as text names every part.
        let later = summary(&[Spec { home: d.clone(), since: Some(150), until: Some(900), model: Source::Stored }], 200).unwrap();
        assert_eq!((later.checks, later.stores[0].model.source), (1, "prior"));
        let text = render(&s);
        assert!(text.contains("learned - today: +0.000") && text.contains("logged - today: -1.500") && text.contains("a model file"), "{text}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A check today's order filled where the skip-greedy prefix skipped a lesson (B = 100, s = 0.15, so
    /// the prefix's 85: A 40, B 50, C 30, D 30 in today's order takes A and C and drops B and D, so `ids`
    /// is A C B D): logged and today are one set, {A, B}, whether the line logs `fill` or predates it
    /// (rebuilt), so logged − today is 0; read in `ids` order, logged would take {A, C, D}.
    #[test]
    fn logged_and_today_are_one_set_where_todays_order_filled() {
        let d = tmp("skip");
        let mk = |check: &str, ms: i64, rank: &str| {
            line("s", check, ms, 100, 2, &["A", "C", "B", "D"], &[1, 1, 3, 3], &[1.0; 4], &[4.0, 2.0, 3.0, 1.0], &[0; 4], &[40, 30, 50, 30], rank)
        };
        let mut logged: serde_json::Value = serde_json::from_str(&mk("c2", 2, "today")).unwrap();
        logged["fill"] = serde_json::json!([0, 2, 1, 3]);
        std::fs::write(d.join("pools.jsonl"), [mk("c1", 1, ""), logged.to_string()].join("\n") + "\n").unwrap();
        let outcomes = [changed("s", "c1", &["B", "D"]), changed("s", "c2", &["B", "D"])];
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        let log = rank::logged(&d, None, None).unwrap();
        for c in &log.checks {
            assert_eq!(c.fill_order(), [0, 2, 1, 3], "A B C D: {}", c.check);
            let s = sets(c, &log.lessons, &RankModel::prior());
            assert_eq!((&s[LOGGED], &s[TODAY], &s[LEARNED]), (&vec![0, 2], &vec![0, 2], &vec![0, 2]), "{}", c.check);
        }
        let s = summary(&[Spec { home: d.clone(), since: None, until: None, model: Source::Stored }], 100).unwrap();
        assert_eq!((s.checks, s.means[LOGGED], s.means[TODAY]), (2, 1.0, 1.0));
        assert_eq!(s.logged_minus_today.map(|d| d.mean), Some(0.0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The store's own model is valued only on the checks after the newest one its fit read, never on
    /// the verdicts it was fit to; the readout says so.
    #[test]
    fn the_stored_model_is_valued_out_of_sample_only() {
        let d = hand_store("stored");
        let mut m = c_first();
        m.trained_ms = 150;
        rank::write(&d, &m).unwrap();
        let s = summary(&[Spec { home: d.clone(), since: None, until: None, model: Source::Stored }], 100).unwrap();
        assert_eq!(s.stores[0].since, Some(151));
        assert!(s.per_check.iter().all(|c| c.ms > 150) && s.checks == 2, "{:?}", s.per_check);
        assert_eq!((s.stores[0].model.source, s.stores[0].model.trained_ms), ("stored", 150));
        assert!(render(&s).contains("out of sample: valued after its fit's newest check (150)"), "{}", render(&s));
        // A later --since stands.
        let s = summary(&[Spec { home: d.clone(), since: Some(500), until: None, model: Source::Stored }], 100).unwrap();
        assert_eq!((s.stores[0].since, s.checks), (Some(500), 1));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The monitor, model-free: logged − today over the checks a learned order filled and only those (c1
    /// at 100: −3; c3 and c4, which today's order or a line before R1 filled, are not read), none before
    /// a learned order filled one; the refit writes it into the model, which `borg status` reads. One
    /// session that differs does not revert (`REVERT_SESSIONS`).
    #[test]
    fn the_refit_measures_logged_against_today_since_the_switch() {
        let d = hand_store("monitor");
        let log = rank::logged(&d, None, None).unwrap();
        let m = monitor(&log).unwrap();
        assert_eq!((m.since_ms, m.checks, m.sessions, m.differed), (100, 1, 1, 1));
        assert!((m.mean + 3.0).abs() < 1e-12 && m.lo == m.mean && m.hi == m.mean, "one session: an interval of width 0, {m:?}");
        let mut today = log.clone();
        today.checks.iter_mut().for_each(|c| c.rank = Some(crate::pools::TODAY.into()));
        assert_eq!(monitor(&today), None);
        let fit = rank::refit(&d).unwrap();
        assert!(fit.fitted && !fit.model.reverted, "one session never reverts: {fit:?}");
        assert_eq!(fit.model.value, Some(m));
        assert_eq!(rank::load(&d).unwrap().value, Some(m));
        let r = crate::top::ranking(&d, None).unwrap().unwrap();
        assert_eq!(r.value.map(|v| (v.mean, v.n)), Some((m.mean, 1)));
        // A concurrent refit that read a newer pool log wrote its model first: this one keeps it, and
        // says it did not fit it, so `refresh` counts no second `rank_fit`.
        let newer = RankModel { trained_ms: i64::MAX, ..c_first() };
        rank::write(&d, &newer).unwrap();
        assert_eq!(rank::refit(&d).unwrap(), rank::Refit { model: newer.clone(), fitted: false });
        assert_eq!(rank::load(&d), Some(newer.clone()));
        let fits = || crate::stats::events(&d).iter().filter(|e| e.kind == crate::stats::RANK_FIT).count();
        let before = fits();
        assert_eq!(rank::refresh(&d), Some(newer));
        assert_eq!(fits(), before, "a kept model is not counted as a fit");
        std::fs::remove_file(rank::path(&d)).unwrap();
        assert!(rank::refresh(&d).is_some());
        assert_eq!(fits(), before + usize::from(crate::learn::learning()), "a fit is counted once");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A store whose learned-filled checks measure worse than today's (−3 changes per check in each of
    /// six sessions, so the interval lies below 0) is reverted at the refit: the model is kept, the hooks
    /// read it as not in use (hook.rs `pool`: today's order) and `borg status` says why. Once the newest
    /// `FIT_SESSIONS` sessions hold no check a learned order filled (here that many later sessions today's
    /// order filled), the monitor has nothing against it and the next refit no longer reverts.
    #[test]
    fn measured_worse_reverts_until_the_evidence_ages_out() {
        let d = tmp("revert");
        let mut pools: Vec<String> = (0..6).map(|i| learned_line(&format!("s{i}"), &format!("c{i}"), 100 + i)).collect();
        let outcomes: Vec<String> = (0..6).map(|i| changed(&format!("s{i}"), &format!("c{i}"), &["C", "E", "B"])).collect();
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        let m = rank::refit(&d).unwrap().model;
        let v = m.value.unwrap();
        assert!(v.hi < 0.0 && (v.mean + 3.0).abs() < 1e-12 && v.checks == 6 && v.differed == 6, "{v:?}");
        assert!(m.reverted && !m.in_use(), "{m:?}");
        let stored = rank::load(&d).unwrap();
        assert!(stored.reverted && !stored.in_use() && stored.today_because() == Some(rank::Today::Reverted));
        let r = crate::top::ranking(&d, None).unwrap().unwrap();
        assert!(!r.learned && r.because.as_deref().is_some_and(|b| b.starts_with("the learned order measured worse: -3.00")), "{r:?}");
        // FIT_SESSIONS later sessions, each a check today's order filled whose pool fit.
        let n = crate::select::policy::FIT_SESSIONS as i64;
        pools.extend((0..n).map(|i| {
            let (session, check) = (format!("t{i}"), format!("d{i}"));
            line(&session, &check, 1_000 + i, 100, 2, &["A", "B"], &[1, 1], &[1.0, 1.0], &[1.0, 1.0], &[0, 0], &[10, 10], "today")
        }));
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        let m = rank::refit(&d).unwrap().model;
        assert!(m.value.is_none() && !m.reverted, "the evidence aged out of the newest sessions: {m:?}");
        assert!(!rank::load(&d).unwrap().reverted);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A revert holds while its evidence stays in the window, whatever today's order fills meanwhile:
    /// `REVERT_SESSIONS` sessions a learned order filled measure −3 each and revert the store; then the
    /// reverted store's checks, each a pool today's order filled with a remainder (logged = today, a
    /// difference of 0), never enter the monitor, so they neither dilute its mean nor lift its upper
    /// bound to 0. It lifts at the first refit where the learned-filled sessions still in the newest
    /// `FIT_SESSIONS` no longer revert: here once the oldest left and three remain.
    #[test]
    fn a_revert_holds_while_its_evidence_stays_in_the_window() {
        let d = tmp("revert-holds");
        let k = rank::REVERT_SESSIONS as i64;
        let mut pools: Vec<String> = (0..k).map(|i| learned_line(&format!("s{i}"), &format!("c{i}"), 100 + i)).collect();
        let outcomes: Vec<String> = (0..k).map(|i| changed(&format!("s{i}"), &format!("c{i}"), &["C", "E", "B"])).collect();
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        let today =
            |i: i64| line(&format!("t{i}"), &format!("d{i}"), 1_000 + i, 100, 1, &["A", "C"], &[1, 3], &[1.0, 0.5], &[1.0, 2.0], &[0, 0], &[60, 60], "today");
        let refit = |pools: &[String]| {
            std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
            rank::refit(&d).unwrap().model
        };
        let first = refit(&pools);
        let v = first.value.unwrap();
        assert!(first.reverted && v.checks == 4 && v.differed == 4 && (v.mean + 3.0).abs() < 1e-12, "{v:?}");
        // Every session but the learned ones today's: all of them still in the window.
        let n = crate::select::policy::FIT_SESSIONS as i64;
        pools.extend((0..n - k).map(today));
        let held = refit(&pools);
        assert!(held.reverted, "today-filled checks do not undo the revert: {held:?}");
        assert_eq!(held.value, first.value, "nor enter the monitor");
        // One session more: the oldest learned one leaves the window, three remain, and it lifts.
        pools.push(today(n));
        let lifted = refit(&pools);
        let v = lifted.value.unwrap();
        assert!(!lifted.reverted && v.checks == 3 && v.differed == 3, "{lifted:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The prior (today's order as a model) takes today's set at every check, so learned − today is 0
    /// exactly, on random checks with ties.
    #[test]
    fn the_prior_values_exactly_as_today() {
        let mut rng = Rng::new(7);
        let lessons: Vec<String> = (0..30).map(|i| format!("L{i}")).collect();
        let prior = RankModel::prior();
        for _ in 0..300 {
            let n = 2 + (rng.next_u64() % 25) as usize;
            let members: Vec<Logged> = (0..n)
                .map(|i| {
                    // Coarse values so scores tie.
                    let rel = (rng.next_u64() % 4) as f64;
                    let (w, trust) = (0.5 + (rng.next_u64() % 3) as f64 * 0.25, 0.5);
                    let member = Member {
                        score: rank::score_of(rel, w, trust),
                        w,
                        trust,
                        act: rng.unit(),
                        q: 0.0,
                        vector: rng.unit() < 0.3,
                        tokens: (rng.next_u64() % 60) as usize,
                    };
                    let role = if i < 3 { 1 } else { (rng.next_u64() % 4) as u8 };
                    Logged {
                        lesson: (rng.next_u64() % 30) as u32,
                        role,
                        pi: if role == 1 { 1.0 } else { rng.unit() },
                        member,
                        changed: rng.unit() < 0.2,
                        grade: 0,
                    }
                })
                .collect();
            let top = members.iter().map(|m| m.member.score).fold(0.0, f64::max);
            let c = LoggedCheck {
                session: 0,
                check: "c".into(),
                ms: 0,
                rank: None,
                top,
                budget: 150,
                prefix: 3,
                members,
                fill: Vec::new(),
                today: Vec::new(),
                moved: false,
            };
            let s = sets(&c, &lessons, &prior);
            assert_eq!(s[TODAY], s[LEARNED]);
        }
    }

    /// `--fit-before MS` fits on the checks before MS only and values those from MS on: a verdict on a
    /// later check leaves the model unchanged, and no valued check is before MS.
    #[test]
    fn fit_before_fits_on_the_checks_before_and_values_the_rest() {
        let d = tmp("fit");
        let mut rng = Rng::new(3);
        let ids: Vec<String> = (0..12).map(|i| format!("L{i}")).collect();
        let id: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (mut pools, mut outcomes) = (Vec::new(), Vec::new());
        for s in 0..40 {
            for c in 0..3 {
                let ms = i64::from(s * 10 + c);
                let bm: Vec<f64> = (0..12).map(|_| 1.0 + 20.0 * rng.unit()).collect();
                let flags: Vec<u8> = (0..12).map(|_| if rng.unit() < 0.3 { 2 } else { 0 }).collect();
                let role: Vec<u8> = (0..12)
                    .map(|i| {
                        if i < 4 {
                            1
                        } else if rng.unit() < 0.3 {
                            3
                        } else {
                            0
                        }
                    })
                    .collect();
                let pi: Vec<f64> = (0..12).map(|i| if i < 4 { 1.0 } else { 0.3 }).collect();
                let (session, check) = (format!("s{s}"), format!("c{s}-{c}"));
                pools.push(line(&session, &check, ms, 120, 4, &id, &role, &pi, &bm, &flags, &[30; 12], "today"));
                let hit: Vec<&str> = (0..12).filter(|&i| role[i] != 0 && rng.unit() < if flags[i] == 2 { 0.6 } else { 0.05 }).map(|i| id[i]).collect();
                outcomes.push(changed(&session, &check, &hit));
            }
        }
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        let cut = 200;
        let spec = Spec { home: d.clone(), since: None, until: None, model: Source::FitBefore(cut) };
        let s = summary(std::slice::from_ref(&spec), 100).unwrap();
        assert_eq!(s.stores[0].model.hash, rank::fit(&d, Some(cut)).unwrap().hash);
        assert_eq!(s.stores[0].model.fit_before, Some(cut));
        assert_eq!(s.stores[0].since, Some(cut));
        assert!(s.per_check.iter().all(|c| c.ms >= cut) && s.checks == 60, "{}", s.checks);
        // A change on a valued check does not reach the fit.
        let mut more = outcomes.clone();
        more.push(changed("s30", "c30-0", &id));
        std::fs::write(d.join("outcomes.jsonl"), more.join("\n") + "\n").unwrap();
        let again = summary(&[spec], 100).unwrap();
        assert_eq!(again.stores[0].model.hash, s.stores[0].model.hash);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Options before the first `--store` apply to every store, after one to it alone; the usage
    /// errors.
    #[test]
    fn options_apply_to_every_store_or_to_the_one_they_follow() {
        let (specs, json) = parse(&["--since", "8", "--store", "a", "--store", "b", "--fit-before", "7", "--until", "9", "--json"]).unwrap();
        assert!(json);
        assert_eq!(specs[0], Spec { home: "a".into(), since: Some(8), until: None, model: Source::Stored });
        assert_eq!(specs[1], Spec { home: "b".into(), since: Some(8), until: Some(9), model: Source::FitBefore(7) });
        let (specs, _) = parse(&["--model", "m.json", "--store", "a"]).unwrap();
        assert_eq!(specs[0].model, Source::File("m.json".into()));
        // The model's source is one option: a store's own --fit-before or --model replaces the global one.
        let (specs, _) = parse(&["--model", "m.json", "--store", "a", "--fit-before", "5", "--store", "b"]).unwrap();
        assert_eq!((&specs[0].model, &specs[1].model), (&Source::FitBefore(5), &Source::File("m.json".into())));
        let (specs, _) = parse(&["--fit-before", "5", "--store", "a", "--model", "n.json"]).unwrap();
        assert_eq!(specs[0].model, Source::File("n.json".into()));
        assert_eq!(parse(&["--store", "a", "--model", "m", "--fit-before", "1"]), Err(Usage::Exclusive("a".into())));
        assert_eq!(parse(&["--store", "a", "--since", "x"]), Err(Usage::NotMs { option: "--since".into(), value: "x".into() }));
        for bad in [
            &["--since", "1"][..],
            &["--store", "a", "--since", "x"],
            &["--store", "a", "--since", "1", "--since", "2"],
            &["--store", "a", "--model", "m", "--fit-before", "1"],
            &["--store", "a", "--since", "1", "--fit-before", "2"],
            &["--store", "a", "--bogus", "1"],
            &["--store"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(main(&["--store"]), 2);
    }
}
