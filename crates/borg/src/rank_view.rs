//! The web's ranking view (borg-web `/api/ranking`): what the learned pool order (rank.rs) does in one
//! store, from one read of its whole pool log (rank.rs `logged`), at 0 tokens. It reads, never changes,
//! a ranking, and computes nothing the estimator (rank_ope.rs) does not: every value is that module's
//! `sets` and `ipw` (logged and today's order on the same random draws), and the live value is its
//! `monitor` over the refit's window.
//!
//! **Which checks.** The estimator's: a pool check not failed whose remainder is not empty (more
//! eligible lessons than the prefix took), the only checks where an order other than the logged one can
//! be valued (rank_ope.rs module doc). A learned-filled check is one a model's order filled (rank_ope.rs
//! `learned_filled`).
//!
//! **What it holds** (`RankView`):
//! - `value`: the refit's live measure (rank_ope.rs `monitor`: logged − today per check over the
//!   learned-filled checks of the newest `FIT_SESSIONS` sessions, 95% session bootstrap at `RESAMPLES`)
//!   and today's order's own changes per check on those very checks, for "+x% over today's";
//! - `cumulative`: the running sum of logged − today over every learned-filled check (of those valued,
//!   as `value`'s) since the first, in time order, one point per session end (its last such check), each
//!   with a 95% session-bootstrap interval of the sum (`cumulative`);
//! - `weeks`: every check of the whole log by UTC week (Monday 00:00), the logged order's and today's
//!   value per check, each with a 95% session bootstrap (wording_replay.rs `bootstrap_with`);
//! - `factors`: per feature (rank.rs `NAMES`), the change in ln(priority per token) a typical step of it
//!   causes under today's order and under the learned one (`factors`);
//! - `checks` and `lessons`: the newest `CHECKS` learned-filled checks with each lesson's place in both
//!   orders and whether each take set holds it, and per lesson seen in at least `SEEN` of them, how the
//!   learned order moved it.
//!
//! Questions and texts of lessons are not here: the page looks them up by id in `/api/lessons`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Serialize;

use crate::clock::DAY_MS;
use crate::memory::Rng;
use crate::pools::NOT_SHOWN;
use crate::rank::{self, K, LN_TOKENS, LoggedCheck, MEANS, NAMES, RankError, RankModel};
use crate::rank_ope::{self, Diff, LOGGED, TODAY};
use crate::wording_replay::{RESAMPLES, SEED, bootstrap_with};

/// Display: the newest learned-filled checks the view lists, each with its lessons in both orders.
/// Enough to step through a day's work; the lessons' summary reads the same checks.
pub const CHECKS: usize = 40;
/// Display: the fewest of those checks a lesson must be eligible at to show in `RankView::lessons`.
/// Method: a mean place over one or two checks is that check's place, not how the order treats the
/// lesson.
pub const SEEN: u32 = 3;

/// The refit's live measure (module doc): rank.rs `Monitor`'s mean, interval, checks, sessions and
/// differing sessions, and `today`, today's order's mean changes per check on those very checks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Live {
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
    pub today: f64,
    pub checks: u32,
    pub sessions: u32,
    pub differed: u32,
}

/// The running sum of logged − today at a session's end (`RankView::cumulative`): its check's ms, the
/// checks summed so far, the sum `v` and its 95% session-bootstrap interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub ms: i64,
    pub n: u32,
    pub v: f64,
    pub lo: f64,
    pub hi: f64,
}

/// One UTC week of the whole log (`RankView::weeks`): its Monday 00:00 in epoch ms, its checks, of those
/// the learned-filled ones, its sessions, and the logged order's (`used`) and today's value per check.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Week {
    pub start_ms: i64,
    pub checks: u32,
    pub learned: u32,
    pub sessions: u32,
    pub used: Diff,
    pub today: Diff,
}

/// One feature's effect (`factors`): a typical step's change in ln(priority per token) under today's
/// order and under the learned one, the learned one's posterior sd on that scale, and the step itself.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Factor {
    pub name: &'static str,
    pub today: f64,
    pub learned: f64,
    pub sd: f64,
    pub step: f64,
}

/// One lesson of a listed check (`Check::members`): its 0-based place in today's fill order and in the
/// order that filled the pool (rank.rs `LoggedCheck::today_order`, `fill_order`), its tokens, role and
/// grade as logged, whether its final verdict was a change, and whether today's and the logged take set
/// hold it (rank_ope.rs `sets`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    pub id: String,
    pub today: u32,
    pub learned: u32,
    pub tokens: usize,
    pub role: u8,
    pub grade: u8,
    pub changed: bool,
    pub in_today: bool,
    pub in_learned: bool,
}

/// A learned-filled check (`RankView::checks`): its id, session, ms, the budget both take sets fill
/// (rank_ope.rs `sets`), whether its prefix moved from today's (pools.rs `moved`), and its members:
/// every lesson either take set holds and every one shown, in the order that filled the pool.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub check: String,
    pub session: String,
    pub ms: i64,
    pub budget: usize,
    pub moved: bool,
    pub members: Vec<Member>,
}

/// A lesson over the listed checks (`RankView::lessons`): its mean 0-based place today and learned, the
/// checks it was eligible at, how often it was shown and changed the work, and how often the learned
/// take set brought it in (`into`: not in today's) or left it out (`out`: only in today's).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lesson {
    pub id: String,
    pub today: f64,
    pub learned: f64,
    pub checks: u32,
    pub shown: u32,
    pub changed: u32,
    pub into: u32,
    pub out: u32,
}

/// The view (module doc). Without a model (rank.rs `load`: none, or one the hooks refuse) `factors` is
/// empty, while `value` still measures the learned-filled checks the log holds (rank_ope.rs `monitor`
/// reads the logged and today's take sets, never the model); without a learned-filled check in the
/// newest `FIT_SESSIONS` sessions `value` is None; without one in the whole log `since_ms` is None and
/// `cumulative`, `checks` and `lessons` are empty.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankView {
    pub value: Option<Live>,
    /// The first check a learned order filled (epoch ms).
    pub since_ms: Option<i64>,
    pub cumulative: Vec<Point>,
    pub weeks: Vec<Week>,
    pub factors: Vec<Factor>,
    pub checks: Vec<Check>,
    pub lessons: Vec<Lesson>,
}

/// A valued check: its index in `Log::checks` and the logged and today's order's value there (`ipw`'s Σ
/// Y/π).
struct Valued {
    at: usize,
    logged: f64,
    today: f64,
}

/// The view of the store `home` (module doc): one read of its whole pool log and outcomes (rank.rs
/// `logged`), its model as the hooks read it (rank.rs `load`: fail-open, a refused file is no model).
/// O(file + checks × n log n + `RESAMPLES` × (sessions + points)).
///
/// # Errors
///
/// As rank.rs `logged`: the pool log, the outcomes or the lessons file exist but cannot be read.
pub fn view(home: &Path) -> Result<RankView, RankError> {
    let log = rank::logged(home, None, None)?;
    Ok(view_of(&log, rank::load(home).as_ref()))
}

/// The view of the pool log `log` under the store's `model` (`view`).
fn view_of(log: &rank::Log, model: Option<&RankModel>) -> RankView {
    let prior = RankModel::prior();
    // The refit's window: the newest `FIT_SESSIONS` sessions (rank.rs `refit`).
    let first = u32::try_from(log.sessions.len().saturating_sub(crate::select::policy::FIT_SESSIONS)).unwrap_or(u32::MAX);
    let mut valued: Vec<Valued> = Vec::new();
    for (at, c) in log.checks.iter().enumerate().filter(|(_, c)| c.members.len() > c.prefix) {
        let sets = rank_ope::sets(c, &log.lessons, &prior);
        let (logged, _) = rank_ope::ipw(c, &sets[LOGGED]);
        let (today, _) = rank_ope::ipw(c, &sets[TODAY]);
        valued.push(Valued { at, logged: logged.y, today: today.y });
    }
    let learned = |v: &&Valued| rank_ope::learned_filled(&log.checks[v.at]);
    // Every learned-filled check in time order, ties in log order.
    let mut filled: Vec<usize> = log.checks.iter().enumerate().filter(|(_, c)| rank_ope::learned_filled(c)).map(|(at, _)| at).collect();
    filled.sort_by_key(|&at| (log.checks[at].ms, at));
    let value = rank_ope::monitor_from(log, first).map(|m| {
        let window: Vec<&Valued> = valued.iter().filter(learned).filter(|v| log.checks[v.at].session >= first).collect();
        let today = if window.is_empty() { 0.0 } else { window.iter().map(|v| v.today).sum::<f64>() / window.len() as f64 };
        Live { mean: m.mean, lo: m.lo, hi: m.hi, today, checks: m.checks, sessions: m.sessions, differed: m.differed }
    });
    let mut diffs: Vec<(i64, usize, u32, f64)> =
        valued.iter().filter(learned).map(|v| (log.checks[v.at].ms, v.at, log.checks[v.at].session, v.logged - v.today)).collect();
    diffs.sort_by_key(|d| (d.0, d.1));
    let newest = &filled[filled.len().saturating_sub(CHECKS)..];
    let mut moves = Moves::new();
    let checks: Vec<Check> = newest.iter().map(|&at| check(log, &log.checks[at], &prior, &mut moves)).collect();
    RankView {
        value,
        since_ms: filled.first().map(|&at| log.checks[at].ms),
        cumulative: cumulative(&diffs, RESAMPLES),
        weeks: weeks(log, &valued, RESAMPLES),
        factors: model.map(|m| factors(log, first, m)).unwrap_or_default(),
        lessons: lessons(log, moves),
        checks,
    }
}

/// Each member's place in `order` (indices into the members, as rank.rs `LoggedCheck::fill_order`
/// gives them). O(n).
fn places(order: &[usize]) -> Vec<u32> {
    let mut at = vec![0u32; order.len()];
    for (p, &i) in order.iter().enumerate() {
        if let Some(slot) = at.get_mut(i) {
            *slot = u32::try_from(p).unwrap_or(u32::MAX);
        }
    }
    at
}

/// Per lesson (an index into `Log::lessons`), how the learned order moved it over the listed checks
/// (`lessons`).
#[derive(Default)]
struct Moved {
    today: f64,
    learned: f64,
    checks: u32,
    shown: u32,
    changed: u32,
    into: u32,
    out: u32,
}

/// `Moved` of every lesson eligible at a listed check.
type Moves = HashMap<u32, Moved>;

/// The listed check `c` (`Check`): its take sets as rank_ope.rs `sets` fills them, every member either
/// holds and every shown one, in the order that filled the pool; every member of it, listed or not,
/// counted into `moves`. O(n log n).
fn check(log: &rank::Log, c: &LoggedCheck, prior: &RankModel, moves: &mut Moves) -> Check {
    let sets = rank_ope::sets(c, &log.lessons, prior);
    let n = c.members.len();
    let held = |set: &[usize]| {
        let mut v = vec![false; n];
        for &i in set {
            if let Some(x) = v.get_mut(i) {
                *x = true;
            }
        }
        v
    };
    let (in_today, in_learned) = (held(&sets[TODAY]), held(&sets[LOGGED]));
    let fill = c.fill_order();
    let (today, learned) = (places(&c.today_order()), places(&fill));
    let mut members = Vec::new();
    for i in fill {
        let m = &c.members[i];
        let shown = m.role != NOT_SHOWN;
        let a = moves.entry(m.lesson).or_default();
        a.today += f64::from(today[i]);
        a.learned += f64::from(learned[i]);
        a.checks += 1;
        a.shown += u32::from(shown);
        a.changed += u32::from(m.changed);
        a.into += u32::from(in_learned[i] && !in_today[i]);
        a.out += u32::from(in_today[i] && !in_learned[i]);
        if in_today[i] || in_learned[i] || shown {
            members.push(Member {
                id: log.lessons.get(m.lesson as usize).cloned().unwrap_or_default(),
                today: today[i],
                learned: learned[i],
                tokens: m.member.tokens,
                role: m.role,
                grade: m.grade,
                changed: m.changed,
                in_today: in_today[i],
                in_learned: in_learned[i],
            });
        }
    }
    let session = log.sessions.get(c.session as usize).cloned().unwrap_or_default();
    Check { check: c.check.clone(), session, ms: c.ms, budget: c.budget, moved: c.moved, members }
}

/// The lessons of `moves` eligible at `SEEN` or more of the listed checks (`Lesson`), by id: every row
/// of those checks counts, listed or not, so a lesson's mean place is over every check it was eligible
/// at, not only those where an order took it or it was shown. O(L log L).
fn lessons(log: &rank::Log, moves: Moves) -> Vec<Lesson> {
    let mut out: Vec<Lesson> = moves
        .into_iter()
        .filter(|(_, a)| a.checks >= SEEN)
        .map(|(l, a)| {
            let n = f64::from(a.checks);
            Lesson {
                id: log.lessons.get(l as usize).cloned().unwrap_or_default(),
                today: a.today / n,
                learned: a.learned / n,
                checks: a.checks,
                shown: a.shown,
                changed: a.changed,
                into: a.into,
                out: a.out,
            }
        })
        .collect();
    out.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The Monday 00:00 UTC (epoch ms) of the week holding `ms`. Day 0 (1970-01-01) was a Thursday. O(1).
fn week_of(ms: i64) -> i64 {
    let day = ms.div_euclid(DAY_MS);
    (day - (day + 3).rem_euclid(7)) * DAY_MS
}

/// The checks `valued` by UTC week (`Week`), oldest first, each order's value per check with its 95%
/// session bootstrap at `resamples` (one stratum: the week's sessions). O(checks + resamples × Σ
/// sessions per week).
fn weeks(log: &rank::Log, valued: &[Valued], resamples: usize) -> Vec<Week> {
    #[derive(Default)]
    struct Acc {
        checks: u32,
        learned: u32,
        /// Per session: Σ logged, Σ today, checks.
        sessions: BTreeMap<u32, (f64, f64, f64)>,
    }
    let mut by: BTreeMap<i64, Acc> = BTreeMap::new();
    for v in valued {
        let c = &log.checks[v.at];
        let a = by.entry(week_of(c.ms)).or_default();
        a.checks += 1;
        a.learned += u32::from(rank_ope::learned_filled(c));
        let s = a.sessions.entry(c.session).or_default();
        s.0 += v.logged;
        s.1 += v.today;
        s.2 += 1.0;
    }
    by.into_iter()
        .map(|(start_ms, a)| {
            let per_check = |pick: fn(&(f64, f64, f64)) -> f64| {
                let sessions: Vec<(f64, f64)> = a.sessions.values().map(|s| (pick(s), s.2)).collect();
                let mean = sessions.iter().map(|s| s.0).sum::<f64>() / f64::from(a.checks.max(1));
                let (lo, hi) = bootstrap_with(std::slice::from_ref(&sessions), resamples);
                Diff { mean, lo, hi }
            };
            Week { start_ms, checks: a.checks, learned: a.learned, sessions: a.sessions.len() as u32, used: per_check(|s| s.0), today: per_check(|s| s.1) }
        })
        .collect()
}

/// A Poisson(1) draw by inversion: one uniform, about two comparisons; `e1` is e^−1, P(0). O(1).
fn poisson1(rng: &mut Rng, e1: f64) -> f64 {
    let u = rng.unit();
    let (mut k, mut p) = (0u32, e1);
    let mut cdf = p;
    // Past 30 the remaining mass is below 1e-32.
    while u > cdf && k < 30 {
        k += 1;
        p /= f64::from(k);
        cdf += p;
    }
    f64::from(k)
}

/// Session `s`'s weight in each of `resamples` resamples (`cumulative`): Poisson(1) draws from a stream
/// of its own, seeded from `SEED` and `s` (SplitMix64 mixes the seed, so the streams do not overlap in
/// practice), the same at every call. O(resamples).
fn weights(s: u32, resamples: usize) -> impl Iterator<Item = f64> {
    let mut rng = Rng::new(Rng::new(SEED.wrapping_add(u64::from(s))).next_u64());
    let e1 = (-1.0f64).exp();
    (0..resamples).map(move |_| poisson1(&mut rng, e1))
}

/// The 2.5th and 97.5th percentiles of `values` at wording_replay.rs `bootstrap_with`'s ranks
/// (round(q·(len − 1))), (0, 0) without any. O(len) (selection, not a sort).
fn band(values: &mut [f64]) -> (f64, f64) {
    let Some(last) = values.len().checked_sub(1) else { return (0.0, 0.0) };
    let rank = |q: f64| ((q * last as f64).round() as usize).min(last);
    let (lo, hi) = (rank(0.025), rank(0.975));
    let (_, &mut low, upper) = values.select_nth_unstable_by(lo, f64::total_cmp);
    let high = if hi == lo { low } else { *upper.select_nth_unstable_by(hi - lo - 1, f64::total_cmp).1 };
    (low, high)
}

/// The running sum of `diffs` (ms, log index, session, logged − today), in time order, one point at
/// each session's last check (`Point`). Its interval is a session bootstrap of the sum, n × the
/// resampled Σd/Σn over the sessions seen so far, as `bootstrap_with` resamples them, drawn as the
/// Poisson bootstrap: each session weighs a Poisson(1) count in each of `resamples` resamples, fixed per
/// session, so a resample grows with the log and each point costs O(resamples) instead of O(resamples ×
/// sessions). Method: the multinomial resample of k sessions cannot be extended to k + 1, so exact
/// resamples would cost O(resamples × sessions²) over the points; Poisson(1) counts are the multinomial's
/// limit, within O(1/k) of it. O(diffs + resamples × (points + session updates)).
fn cumulative(diffs: &[(i64, usize, u32, f64)], resamples: usize) -> Vec<Point> {
    let mut last: HashMap<u32, usize> = HashMap::new();
    for (p, d) in diffs.iter().enumerate() {
        last.insert(d.2, p);
    }
    let mut sums = vec![(0.0f64, 0.0f64); resamples];
    // Each session's Σd and checks since the last point, applied to the resamples at the next one.
    let mut pending: HashMap<u32, (f64, f64)> = HashMap::new();
    let (mut v, mut n) = (0.0, 0u32);
    let mut values: Vec<f64> = Vec::with_capacity(resamples);
    let mut out = Vec::new();
    for (p, &(ms, _, session, d)) in diffs.iter().enumerate() {
        v += d;
        n += 1;
        let e = pending.entry(session).or_default();
        e.0 += d;
        e.1 += 1.0;
        if last.get(&session) != Some(&p) {
            continue;
        }
        for (s, (dd, dn)) in pending.drain() {
            for (sum, w) in sums.iter_mut().zip(weights(s, resamples)) {
                sum.0 += w * dd;
                sum.1 += w * dn;
            }
        }
        values.clear();
        values.extend(sums.iter().filter(|s| s.1 > 0.0).map(|s| f64::from(n) * s.0 / s.1));
        let (lo, hi) = band(&mut values);
        out.push(Point { ms, n, v, lo, hi });
    }
    out
}

/// Per feature (`NAMES`' order), the change in ln(priority per token) a typical step of it causes
/// (`Factor`): the step is the feature's sd (rank.rs `features`) over the window's shown rows, those
/// the fit reads (rank.rs `rows`: role ≠ 0, π > 0, a score and tokens); the key is anchor × ratio, so
/// its elasticity in feature k is `MEANS`ₖ under today's order and the coefficient βₖ under the learned
/// one, less 1 on `ln_tokens` because the key is per token. O(rows × K).
fn factors(log: &rank::Log, first: u32, model: &RankModel) -> Vec<Factor> {
    // Welford's running mean and sum of squares per feature.
    let (mut n, mut mean, mut m2) = (0.0f64, [0.0f64; K], [0.0f64; K]);
    for c in log.checks.iter().filter(|c| c.session >= first) {
        for m in &c.members {
            if m.role == NOT_SHOWN || m.pi.is_nan() || m.pi <= 0.0 || m.member.tokens == 0 {
                continue;
            }
            let Some(x) = rank::features(&m.member, c.top) else { continue };
            n += 1.0;
            for k in 0..K {
                let d = x[k] - mean[k];
                mean[k] += d / n;
                m2[k] += d * (x[k] - mean[k]);
            }
        }
    }
    (0..K)
        .map(|k| {
            let step = if n > 0.0 { (m2[k] / n).sqrt() } else { 0.0 };
            let per_token = if k == LN_TOKENS { 1.0 } else { 0.0 };
            Factor { name: NAMES[k], today: (MEANS[k] - per_token) * step, learned: (model.coef[k] - per_token) * step, sd: model.sd[k] * step, step }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // Not production code: tests may unwrap, expect and panic (docs/design/errors.md).
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::rank_ope::tests::{c_first, changed, learned_line, line, tmp};

    const WEEK: i64 = 7 * DAY_MS;
    /// A Monday 00:00 UTC: 2026-11-02.
    const MONDAY: i64 = 1_793_577_600_000;

    /// A check today's order filled, with a remainder: A in the prefix, C a tail draw at π 0.5, each 60
    /// tokens in a budget of 100, so both orders take A alone.
    fn today_line(session: &str, check: &str, ms: i64) -> String {
        line(session, check, ms, 100, 1, &["A", "C"], &[1, 3], &[1.0, 0.5], &[1.0, 2.0], &[0, 0], &[60, 60], "today")
    }

    /// A learned-filled check with grades and a moved prefix (rank_ope.rs tests' `learned_line`).
    fn graded_line(session: &str, check: &str, ms: i64) -> String {
        let mut v: serde_json::Value = serde_json::from_str(&learned_line(session, check, ms)).unwrap();
        v["grade"] = serde_json::json!([3, 0, 2, 0, 0, 0]);
        v["moved"] = true.into();
        v.to_string()
    }

    /// A store over two weeks: week 1 three sessions today's order filled (s0 changed by A, s1 by C, s2
    /// nothing); week 2 four sessions a learned order filled (l0..l3, two checks each, the first
    /// changed by C, E and B, the second by E alone) and one more today-filled check in l3.
    fn store(tag: &str) -> std::path::PathBuf {
        let d = tmp(&format!("view-{tag}"));
        let mut pools = Vec::new();
        let mut outcomes = Vec::new();
        for i in 0..3 {
            let (s, c) = (format!("s{i}"), format!("t{i}"));
            pools.push(today_line(&s, &c, MONDAY + i64::from(i) * 1_000));
        }
        outcomes.push(changed("s0", "t0", &["A"]));
        outcomes.push(changed("s1", "t1", &["C"]));
        for i in 0..4i64 {
            let s = format!("l{i}");
            let at = MONDAY + WEEK + i * 10_000;
            pools.push(graded_line(&s, &format!("a{i}"), at));
            pools.push(graded_line(&s, &format!("b{i}"), at + 1_000));
            outcomes.push(changed(&s, &format!("a{i}"), &["C", "E", "B"]));
            outcomes.push(changed(&s, &format!("b{i}"), &["E"]));
        }
        pools.push(today_line("l3", "t9", MONDAY + WEEK + 50_000));
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        d
    }

    fn with_model(d: &Path) -> RankModel {
        let mut m = c_first();
        m.coef[LN_TOKENS] = 0.25;
        m.sd = [0.5; K];
        m.hash = m.content_hash();
        rank::write(d, &m).unwrap();
        m
    }

    /// Each week holds its checks with a remainder, and each order's value per check is rank_ope.rs
    /// `ipw` of its `sets` target, averaged over the week's checks; the interval holds the mean.
    #[test]
    fn the_weeks_value_each_check_as_the_estimator_does() {
        let d = store("weeks");
        with_model(&d);
        let v = view(&d).unwrap();
        let log = rank::logged(&d, None, None).unwrap();
        let prior = RankModel::prior();
        let mut want: BTreeMap<i64, (u32, f64, f64)> = BTreeMap::new();
        for c in &log.checks {
            let s = rank_ope::sets(c, &log.lessons, &prior);
            let e = want.entry(week_of(c.ms)).or_default();
            e.0 += 1;
            e.1 += rank_ope::ipw(c, &s[LOGGED]).0.y;
            e.2 += rank_ope::ipw(c, &s[TODAY]).0.y;
        }
        assert_eq!(v.weeks.len(), 2);
        for (w, (start, (n, used, today))) in v.weeks.iter().zip(want) {
            assert_eq!((w.start_ms, w.checks), (start, n));
            assert!((w.used.mean - used / f64::from(n)).abs() < 1e-12 && (w.today.mean - today / f64::from(n)).abs() < 1e-12, "{w:?}");
            assert!(w.used.lo <= w.used.mean && w.used.mean <= w.used.hi && w.today.lo <= w.today.hi, "{w:?}");
        }
        assert_eq!((v.weeks[0].start_ms, v.weeks[0].learned, v.weeks[0].sessions), (MONDAY, 0, 3));
        assert_eq!((v.weeks[1].start_ms, v.weeks[1].learned, v.weeks[1].sessions, v.weeks[1].checks), (MONDAY + WEEK, 8, 4, 9));
        // Week 1: today's order filled, so the two lines are one: A changed at t0 (1), C's tail draw at
        // t1 is in neither take set.
        assert_eq!((v.weeks[0].used.mean, v.weeks[0].today.mean), (1.0 / 3.0, 1.0 / 3.0));
        // A week starts on Monday 00:00 UTC.
        assert_eq!((week_of(MONDAY), week_of(MONDAY - 1), week_of(MONDAY + WEEK - 1)), (MONDAY, MONDAY - WEEK, MONDAY));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The live value is the refit's monitor (rank_ope.rs `monitor` over the refit's read, which the
    /// refit writes into the model), with today's value per check on those very checks; the running sum
    /// ends at mean × checks, one point per session, and both are deterministic.
    #[test]
    fn the_live_value_is_the_refits_monitor_and_the_running_sum_ends_at_its_total() {
        let d = store("live");
        with_model(&d);
        let v = view(&d).unwrap();
        let window = rank::logged(&d, Some(crate::select::policy::FIT_SESSIONS), None).unwrap();
        let m = rank_ope::monitor(&window).unwrap();
        let live = v.value.unwrap();
        assert_eq!((live.mean, live.lo, live.hi, live.checks, live.sessions, live.differed), (m.mean, m.lo, m.hi, m.checks, m.sessions, m.differed));
        // a: logged {E, A} 1, today {A, B, D} 4 (B at π 0.25); b: logged 1 (E), today 0.
        assert_eq!((live.checks, live.mean, live.today), (8, -1.0, 2.0));
        let first = MONDAY + WEEK;
        assert_eq!(v.since_ms, Some(first));
        let ends: Vec<(i64, u32, f64)> = v.cumulative.iter().map(|p| (p.ms, p.n, p.v)).collect();
        assert_eq!(ends, [(first + 1_000, 2, -2.0), (first + 11_000, 4, -4.0), (first + 21_000, 6, -6.0), (first + 31_000, 8, -8.0)]);
        let end = v.cumulative.last().unwrap();
        assert!((end.v - live.mean * f64::from(live.checks)).abs() < 1e-12 && end.n == live.checks);
        // Every session differs by −2 over its two checks: each resample's sum is −1 per check, exactly.
        assert!(v.cumulative.iter().all(|p| p.lo == p.v && p.hi == p.v), "{:?}", v.cumulative);
        assert_eq!(view(&d).unwrap(), v, "deterministic");
        assert_eq!(rank::refit(&d).unwrap().model.value, Some(m), "the refit's own measure");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The running sum follows the checks in time order across interleaved sessions: a point at each
    /// session's last check, the sum of every check up to it, its interval around a varying sum.
    #[test]
    fn the_running_sum_puts_a_point_at_each_sessions_end_in_time_order() {
        let diffs = [(1, 0, 0, 1.0), (2, 1, 1, -2.0), (3, 2, 0, 4.0), (4, 3, 2, 0.5), (5, 4, 1, 1.0)];
        let pts = cumulative(&diffs, 500);
        let at: Vec<(i64, u32, f64)> = pts.iter().map(|p| (p.ms, p.n, p.v)).collect();
        assert_eq!(at, [(3, 3, 3.0), (4, 4, 3.5), (5, 5, 4.5)]);
        assert!(pts.iter().all(|p| p.lo <= p.hi && p.lo < p.v && p.v < p.hi), "{pts:?}");
        assert_eq!(cumulative(&diffs, 500), pts);
        assert!(cumulative(&[], 500).is_empty());
        // The percentiles at bootstrap_with's ranks.
        let mut v: Vec<f64> = (0..201).rev().map(f64::from).collect();
        assert_eq!(band(&mut v), (5.0, 195.0));
        assert_eq!(band(&mut [7.0]), (7.0, 7.0));
        assert_eq!(band(&mut []), (0.0, 0.0));
    }

    /// A listed check's members are every lesson either take set of rank_ope.rs `sets` holds and every
    /// shown one, at their places in today's fill order and the order that filled the pool, with the
    /// grade, the verdict and the moved prefix as logged; the lessons over the listed checks count them.
    #[test]
    fn the_listed_checks_hold_the_estimators_take_sets() {
        let d = store("checks");
        with_model(&d);
        let v = view(&d).unwrap();
        let log = rank::logged(&d, None, None).unwrap();
        assert_eq!(v.checks.len(), 8);
        assert!(v.checks.windows(2).all(|w| w[0].ms <= w[1].ms));
        for k in &v.checks {
            let c = log.checks.iter().find(|c| c.check == k.check).unwrap();
            let s = rank_ope::sets(c, &log.lessons, &RankModel::prior());
            let ids = |set: &[usize]| {
                let mut v: Vec<String> = set.iter().map(|&i| log.lessons[c.members[i].lesson as usize].clone()).collect();
                v.sort();
                v
            };
            let mine = |f: fn(&Member) -> bool| {
                let mut v: Vec<String> = k.members.iter().filter(|m| f(m)).map(|m| m.id.clone()).collect();
                v.sort();
                v
            };
            assert_eq!(mine(|m| m.in_today), ids(&s[TODAY]));
            assert_eq!(mine(|m| m.in_learned), ids(&s[LOGGED]));
            assert_eq!((k.budget, k.moved), (100, true));
        }
        // Fill order E A C B D F, today's A B E C D F: F (π 0, not shown) is in no take set and not listed.
        let a0 = &v.checks[0];
        let row: Vec<_> = a0.members.iter().map(|m| (m.id.as_str(), m.today, m.learned, m.role, m.grade, m.changed, m.in_today, m.in_learned)).collect();
        assert_eq!(
            row,
            [
                ("E", 2, 0, 1, 3, true, false, true),
                ("A", 0, 1, 1, 0, false, true, true),
                ("C", 3, 2, 2, 2, true, false, false),
                ("B", 1, 3, 3, 0, true, true, false),
                ("D", 4, 4, 0, 0, false, true, false),
            ]
        );
        assert_eq!((a0.session.as_str(), a0.members.iter().map(|m| m.tokens).sum::<usize>()), ("l0", 35 + 40 + 50 + 30 + 30));
        // Over the eight checks: E brought in each time, B and D pushed out, A in both; C changed the
        // work at four, shown at all eight; F, listed nowhere, still counts at its places.
        let by: HashMap<&str, &Lesson> = v.lessons.iter().map(|l| (l.id.as_str(), l)).collect();
        assert_eq!(v.lessons.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D", "E", "F"]);
        let f = by["F"];
        assert_eq!((f.today, f.learned, f.checks, f.shown, f.changed, f.into, f.out), (5.0, 5.0, 8, 0, 0, 0, 0));
        let e = by["E"];
        assert_eq!((e.today, e.learned, e.checks, e.shown, e.changed, e.into, e.out), (2.0, 0.0, 8, 8, 8, 8, 0));
        let b = by["B"];
        assert_eq!((b.checks, b.shown, b.changed, b.into, b.out), (8, 8, 4, 0, 8));
        assert_eq!((by["D"].out, by["D"].shown, by["A"].into, by["A"].out), (8, 0, 0, 0));
        assert_eq!((by["C"].changed, by["C"].today, by["C"].learned), (4, 3.0, 2.0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Each factor is a typical step (the sd over the window's shown rows the fit reads) times the
    /// elasticity of priority per token: `MEANS` today, the coefficient learned, each less 1 on
    /// `ln_tokens`; the sd on that scale.
    #[test]
    fn the_factors_scale_each_elasticity_by_a_typical_step() {
        let d = store("factors");
        let m = with_model(&d);
        let v = view(&d).unwrap();
        let log = rank::logged(&d, None, None).unwrap();
        let mut xs: Vec<rank::Features> = Vec::new();
        for c in &log.checks {
            for x in c.members.iter().filter(|x| x.role != NOT_SHOWN && x.pi > 0.0 && x.member.tokens > 0) {
                xs.extend(rank::features(&x.member, c.top));
            }
        }
        assert_eq!(v.factors.iter().map(|f| f.name).collect::<Vec<_>>(), NAMES);
        for (k, f) in v.factors.iter().enumerate() {
            let mean = xs.iter().map(|x| x[k]).sum::<f64>() / xs.len() as f64;
            let step = (xs.iter().map(|x| (x[k] - mean).powi(2)).sum::<f64>() / xs.len() as f64).sqrt();
            let minus = if k == LN_TOKENS { 1.0 } else { 0.0 };
            assert!((f.step - step).abs() < 1e-9, "{f:?} {step}");
            assert!((f.today - (MEANS[k] - minus) * step).abs() < 1e-9 && (f.learned - (m.coef[k] - minus) * step).abs() < 1e-9, "{f:?}");
            assert!((f.sd - 0.5 * step).abs() < 1e-9);
        }
        // Tokens vary (30 to 60), so length has a step: today's key is the score, which length leaves
        // alone (1 − 1 = 0); the learned one's 0.25 − 1 favours short lessons.
        let t = v.factors[LN_TOKENS];
        assert!(t.step > 0.0 && t.today == 0.0 && (t.learned + 0.75 * t.step).abs() < 1e-12, "{t:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The view's CPU time on a store copy (`BORG_RANK_BENCH_STORE`, as rank.rs `fit_benchmark`),
    /// `BORG_RANK_BENCH_ITERS` views (default 1): the read (rank.rs `logged`) and the rest apart, each the
    /// process's CPU time over it (rank.rs tests' `cpu`). Run alone, on one core: `taskset -c 3 cargo test
    /// -p borg-ai --lib rank_view::tests::view_benchmark -- --ignored --nocapture --test-threads 1`.
    #[test]
    #[ignore = "a benchmark on a store copy"]
    fn view_benchmark() {
        use crate::rank::tests::cpu;
        let Some(home) = std::env::var_os("BORG_RANK_BENCH_STORE").map(std::path::PathBuf::from) else { return };
        let iters: usize = std::env::var("BORG_RANK_BENCH_ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        for _ in 0..iters {
            let start = cpu();
            let log = rank::logged(&home, None, None).unwrap();
            let read = cpu();
            let v = view_of(&log, rank::load(&home).as_ref());
            let done = cpu();
            println!(
                "cpu: read {:?} view {:?}; sessions {} checks {} weeks {} points {} listed {} lessons {} value {:?}",
                read.saturating_sub(start),
                done.saturating_sub(read),
                log.sessions.len(),
                log.checks.len(),
                v.weeks.len(),
                v.cumulative.len(),
                v.checks.len(),
                v.lessons.len(),
                v.value
            );
        }
    }

    /// Without a model there is no factor, but the live value, the weeks and the learned-filled checks
    /// still show from the log (an erase or a VERSION bump leaves the log's evidence); without a
    /// learned-filled check nothing of the learned order shows.
    #[test]
    fn without_a_model_or_a_learned_check_the_log_still_shows() {
        let d = store("none");
        let v = view(&d).unwrap();
        assert!(v.factors.is_empty(), "{v:?}");
        let live = v.value.unwrap();
        let end = v.cumulative.last().unwrap();
        assert!(live.checks == 8 && (end.v - live.mean * f64::from(live.checks)).abs() < 1e-12, "{live:?}");
        assert_eq!((v.weeks.len(), v.checks.len(), v.cumulative.len(), v.since_ms), (2, 8, 4, Some(MONDAY + WEEK)));
        // A refused model file is no model (fail-open, as the hooks read it).
        std::fs::write(rank::path(&d), "{").unwrap();
        assert_eq!(view(&d).unwrap(), v);
        std::fs::remove_dir_all(&d).unwrap();

        let d = tmp("view-today");
        let pools: Vec<String> = (0..3).map(|i| today_line(&format!("s{i}"), &format!("t{i}"), MONDAY + i)).collect();
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        with_model(&d);
        let v = view(&d).unwrap();
        assert!(v.value.is_none() && v.since_ms.is_none() && v.cumulative.is_empty() && v.checks.is_empty() && v.lessons.is_empty(), "{v:?}");
        assert_eq!((v.weeks.len(), v.weeks[0].checks, v.factors.len()), (1, 3, K));
        // No pool log at all: an empty view.
        std::fs::remove_file(d.join("pools.jsonl")).unwrap();
        let v = view(&d).unwrap();
        assert!(v.weeks.is_empty() && v.since_ms.is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A reverted store keeps showing the evidence that reverted it: the live value below 0 and the
    /// model's factors. Once that evidence leaves the refit's newest `FIT_SESSIONS` sessions the live
    /// value is gone, while the running sum and the listed checks, over the whole log, keep it.
    #[test]
    fn a_reverted_store_shows_its_evidence_until_it_leaves_the_window() {
        let d = tmp("view-revert");
        let k = rank::REVERT_SESSIONS as i64;
        let mut pools: Vec<String> = (0..k).map(|i| learned_line(&format!("s{i}"), &format!("c{i}"), 100 + i)).collect();
        let outcomes: Vec<String> = (0..k).map(|i| changed(&format!("s{i}"), &format!("c{i}"), &["C", "E", "B"])).collect();
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        std::fs::write(d.join("outcomes.jsonl"), outcomes.join("\n") + "\n").unwrap();
        with_model(&d);
        let m = rank::refit(&d).unwrap().model;
        assert!(m.reverted, "{m:?}");
        let v = view(&d).unwrap();
        let live = v.value.unwrap();
        assert!(live.hi < 0.0 && live.mean == -3.0 && live.today == 4.0 && live.checks == 4, "{live:?}");
        assert_eq!((v.factors.len(), v.factors[0].learned), (K, m.coef[0] * v.factors[0].step));
        let n = crate::select::policy::FIT_SESSIONS as i64;
        pools.extend((0..n).map(|i| today_line(&format!("t{i}"), &format!("d{i}"), 1_000 + i)));
        std::fs::write(d.join("pools.jsonl"), pools.join("\n") + "\n").unwrap();
        let v = view(&d).unwrap();
        assert!(v.value.is_none(), "{:?}", v.value);
        assert_eq!((v.cumulative.len(), v.cumulative.last().map(|p| p.v), v.checks.len(), v.since_ms), (4, Some(-12.0), 4, Some(100)));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
