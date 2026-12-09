//! Rewordings (the wording track, attempt 2): candidate wordings of a too-broad lesson, scored by the
//! replay before any is kept, `borg memory reword`, and the one format of `<store>/variants.jsonl` every
//! reader uses.
//!
//! A lesson is too broad when it is delivered where its point never comes up: the judge's verdicts on
//! it are `asked_not_arisen` far more often than the store's. Its question and facets decide where it is
//! delivered (BM25 indexes each as a document of the lesson's group), so a rewording replaces the whole
//! group: question, facets and consequence. Whether a rewording helps is measured before it is shown to
//! anyone (`reports/wording.md`, "Amendment 2026-12-08 (4)", the pre-registration this implements); until
//! then a variant changes nothing a drone sees.
//!
//! **The cutoff T** (`cutoff`). The one the store's lines record (`recorded`), once its first run
//! recorded one, so a store keeps one cutoff while its log grows (a `--before` that differs is refused, as
//! are lines that record two); before that `--before`, else the moment of the run. Every line records T,
//! so the replay never scores a choice on deliveries whose reasons it read. (`split_of`, the time split
//! of attempt 1, stays the default cutoff of `borg debug wording` for a store without lines.)
//!
//! **Which lessons** (`verdicts`, `flagged`). From the store's own outcome log, before T: per lesson, a
//! = its arisen verdicts (`asked_then_changed`, `asked_ignored`, `asked_consequence_remains`) and n = its
//! not-arisen ones (`asked_not_arisen`), one per (record, lesson); θ̄ = the store's pooled arisen rate over
//! the same records. A lesson is flagged when P(θ < θ̄) ≥ `FLAG_LEVEL` under Beta(1 + a, 1 + n).
//! Placebo-channel records (outcome.rs `PLACEBO`) are left out, as every reader of results leaves them
//! out (outcome.rs `is_result`). Records copied from another store's log carry no mark: `--copied-from
//! DIR` names that store, and the leading run of this log's records that are records of its log too
//! (`copied_prefix`, the rule of the Slice 0 pre-registration) is left out; once lines record whether one
//! was (`copied`), a run must leave one out alike. A lesson that already has a line for its current
//! wording (a variant, `kept`, or a void the void rule counts) is not asked again; one with an `unusable`
//! void only is planned again (asked if stage 1 finds evidence), and so is one with lines of attempt 1
//! only (`Line::attempt_two`: no `attempt` 2, though they record `before`), which are no answers of
//! attempt 2, set no T and count in no void share.
//!
//! **Stage 1, the evidence (0 tokens).** The replay (wording_replay.rs `score`, injected as `Scorer`)
//! scores the stored wording of each lesson still to ask over the training window `[T − TRAIN_DAYS, T)`.
//! It names the judged channels (identity-replay fidelity at least the anchor in that window); with none,
//! nothing is asked. The evidence a lesson needs is a replayable "came up" delivery: at least one `up`
//! delivery on a judged channel in the window that the replay of its stored wording reaches
//! (`evidence`: `LessonScores::a`, `up.a ≥ 1`; amendment (5), so "loses no up delivery" is never
//! vacuous). A lesson without one, or scored for another wording than its current one, is
//! `no_evidence`: not asked, nothing written, looked at again next run. The replay also gives the words
//! its useful deliveries matched on (`LessonScores::matched`).
//!
//! **The candidates** (`prompt`, `decide`). One model call per asked lesson (`ask_model_in`, purpose
//! `reword`, its cost on the `model_call` event of the store it rewords and on the line), the prompt on
//! stdin (runner.rs). Input: the lesson's question, facets, situations, consequence and area, its incident
//! (cues.rs `incident_of`), the matched words (every candidate must keep them), and the judge's reasons of
//! its verdicts before T, fitted to the judge's measured effective length (judge_length.rs), never cut by
//! a count: the came-up reasons first, newest first, then the never-came-up ones in the room left
//! (`fit`). The answer `{candidates: [{direction, question, facets, consequence, why}]}` holds at most one
//! candidate per direction (narrow, broaden, re-term; a second of one direction is dropped). A candidate
//! whose question is a paraphrase of the old one (`PARAPHRASE`) or empty is dropped before scoring. The
//! answer is void when the model proposes none (`not_narrowed`), when every candidate was a paraphrase
//! (`paraphrase`), or when it is no answer (`unusable`: not the schema, or only empty questions); a void
//! is recorded without text.
//!
//! **Stage 2, the choice (0 tokens, `choose`).** The answers' candidates are scored in one replay over
//! the same window, each swapped in for its lesson alone. A candidate wins when it loses no `up` delivery
//! A reached and cuts at least one `never` delivery; among winners, the most `never` cut, then the fewest
//! added unlabelled reaches (`extra_b`), then the first. With no winner A is kept: a `kept` line. Stage 2
//! must stand on stage 1's evidence (`settle`): an answer's candidates scored for another wording than
//! the one asked about (`LessonScores::base`), a replay that judges other channels than stage 1 (or
//! none), or a stored wording that no longer has `evidence` write nothing (a failure, exit 1): the next
//! run looks at the lesson again, and stage 1 decides afresh whether it is asked (it is, at one more call,
//! only when stage 1 finds evidence again). An answer an erase dropped or a concurrent run raced is
//! counted as that, not as a failure, whatever stage 2 gave it (`append`). The level probe ("never delivered early", `LessonScores::no_early`) is recorded and
//! reported over the lessons whose scored line was written, never chosen.
//!
//! **The void share** the pre-registration's 30% rule reads (`VOID_STOP`, `Tried::void_share`): not
//! narrowed + paraphrase over the answered lines (variants, `kept` and those voids); `kept` is listed
//! apart; an `unusable` void is no answer (a transient schema failure): listed apart, and planned again.
//!
//! **The file**, `<store>/variants.jsonl`: local, append-only, never synced (not among borg-mesh
//! lines.rs `SYNCED`). One line per answer. A variant: `{"id", "base", "question", "facets",
//! "consequence", "why", "direction", "chosen", "candidates", "a", "no_early", "ms", "model", "usd",
//! "before", "copied", "attempt"}`, its top-level text the chosen candidate's, `chosen` its index in `candidates`
//! (each `{direction, question, facets, consequence, why, score}`), `a` the stored wording's score and
//! `no_early` the probe's. `kept`: the same without the top-level text, `direction` and `chosen`, with
//! `"void": "kept"`. Any other void: `{"id", "base", "ms", "model", "usd", "before", "copied", "void", "attempt"}`.
//! `attempt` is `ATTEMPT` (2) on every line this code writes; attempt 1's lines have none.
//! `base` is the wording it rewords (conscience.rs `Challenge::ver`, `id@vN#hash`): once a merge gives
//! the lesson a new wording, its lines are stale and `open` ignores them. `before` is T, shared by every
//! line of a store; `copied` whether a copied prefix of the log was left out. `borg memory forget` erases
//! a lesson's lines by id and searches their question, facets, consequence and why, the candidates' too,
//! by text (forget.rs, forget/text.rs `VARIANTS`).
//!
//! **Erases.** A lesson erased (forget.rs) is never asked about: it is not loaded, and the erases are
//! looked at again before each call (`Erased::current`, two stats when unchanged). When an erase came
//! since the prompts were read, by id or by text, every prompt is read again from the store as the erase
//! left it, under the store's write fence (fence.rs), so no erase runs during that read
//! (`prompts_now`); a lesson gone or reworded meanwhile is not asked this run. The matched words are kept
//! from stage 1: they are words of the lesson's own question and facets, which an erase of them takes
//! with the lesson. The lines are appended after the scoring, each under the fence and only when no erase
//! came since its prompt was read, or one came and the store still gives the very prompt sent
//! (`unchanged`: the prompts read again once per change, so the erase took nothing the prompt, and so the
//! answer, held); else it is dropped (its cost counted; the model did answer, so it counts as a success
//! for giving up, `Run::given_up`) and the next run looks at the lesson again. An answer whose wording a concurrent run
//! settled first, or whose cutoff is not the one a concurrent run recorded, is raced (`fits`): nothing
//! written, counted apart from the dropped ones. "Came since" compares the erases'
//! contents (`same`), not two reads of them: two threads that read the same files read the same erases.
//!
//! **Off.** `BORG_REWORD=off`: the command asks nothing and writes nothing.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::conscience::Challenge;
use crate::facets::Ask;
use crate::forget::Erased;
use crate::jsonl::{Scalar, Str, Text};
use crate::wording_replay::{Candidate, Channel, LessonScores, Probed, ReplayError, Score, Scored, Window};
use crate::{learn, outcome};

/// The variants file beside a store's `lessons.jsonl`.
pub const FILE: &str = "variants.jsonl";

/// Method: a lesson is flagged as too broad when the posterior chance that its arisen rate is below the
/// store's pooled rate is at least this: the conventional 95% evidence level Slice 0 used, pre-registered
/// in `reports/wording.md` ("Amendment 2026-12-08 (2)", flag rule). An evidence level, not a tuned cap.
pub const FLAG_LEVEL: f64 = 0.95;

/// Method: a rewrite whose question shares at least this share of its content words with the old
/// question (Jaccard, `content_words`) is a paraphrase and void: the evaluation rule pre-registered in
/// `reports/wording.md` ("Amendment 2026-12-08 (2)", rewrite). A probe of whether rewriting works, not a
/// product cap.
pub const PARAPHRASE: f64 = 0.9;

/// Method: the time split, attempt 1's cutoff and still `borg debug wording`'s default for a store without
/// lines, is the time point before which this share of the store's verdict records lie (`split_ms`),
/// pre-registered in `reports/wording.md` ("Amendment 2026-12-08 (2)", time split; enforced by "(3)").
pub const SPLIT: f64 = 0.7;

/// Method: the training window is the days before the cutoff T, `[T − TRAIN_DAYS, T)`: the replay
/// reproduces early (0.93–0.99) and live (0.84–0.88) deliveries within 28 days and not over the whole
/// history (0.71 / 0.63), measured 2026-12-08 and pre-registered in `reports/wording.md` ("Amendment
/// 2026-12-08 (4)").
pub const TRAIN_DAYS: i64 = 28;

/// Method: the rewording track stops when more than this share of the answered rewrites is void (not
/// narrowed or a paraphrase, `Tried::void_share`): the kill rule pre-registered in `reports/wording.md`
/// ("Amendment 2026-12-08 (2)", rewrite). A probe of whether rewriting works, not a product cap.
pub const VOID_STOP: f64 = 0.3;

/// Words of a question that are no content: the house form's own ("Before … in …, has … been
/// considered?", learn/regret.rs `FIELDS`) and a question's function words. Taken out with queen.rs
/// `words`'s filler before the paraphrase test.
const QUESTION_WORDS: [&str; 23] = [
    "has",
    "have",
    "been",
    "being",
    "considered",
    "does",
    "did",
    "are",
    "was",
    "were",
    "when",
    "what",
    "which",
    "who",
    "how",
    "why",
    "any",
    "its",
    "not",
    "there",
    "they",
    "them",
    "than",
];

/// The prompt's instructions, fixed with the pre-registration (house style: learn/regret.rs `FIELDS`).
pub const PROMPT: &str = "You reword one lesson of an engineering team's memory. A coding agent is shown the lesson when the \
words of its question or of one of its facets match the work (a word search; each facet is searched on its own); afterwards a \
judge reads the work and says whether the lesson's point came up. This lesson is shown too often where its point never comes \
up. Propose candidate wordings, at most one per direction:
- narrow: ask it only in the kind of situation where its risk arises, in the form \"Before <doing X> in <kind of situation>, \
has <risk Y> been considered?\".
- broaden: name the shared risk behind every case where its point came up, so it applies to that risk wherever it arises.
- re-term: keep where it applies, but word it in the terms of the work where its point comes up, not of the work where it never \
does.

Rules:
- Each candidate is a whole wording: question, facets (short alternative phrasings the search matches, like the lesson's own), \
consequence and why (one sentence: what you changed and why).
- Keep the concern. You may tighten the consequence to fit the candidate; otherwise repeat it.
- Every candidate must keep the matched words below: the useful cases matched on them.
- A candidate must no longer match the work the \"never came up\" reasons describe, and must still match every case the \
\"came up\" reasons describe.
- No project, repository, product, class, file or person names; keep the technical substance, general enough to transfer.
- Do not paraphrase: a question that would be shown in the same work as the old one is no candidate.
- If no direction can do this, answer with an empty list of candidates.";

/// The prompt's section of the words the useful cases matched on.
const MATCHED: &str = "\n\n## Words the useful cases matched on (every candidate must keep them)\n";
/// The prompt's section of reasons where the point came up.
const CAME_UP: &str = "\n\n## Where its point came up (every candidate must keep matching)\n";
/// The prompt's section of reasons where the point never came up.
const NEVER: &str = "\n\n## Where its point never came up (every candidate must stop matching)\n";
/// An empty section's line.
const NONE: &str = "(none recorded)\n";
/// The line of a section whose reasons were all left out: the lesson and its incident fill the budget.
const LEFT_OUT: &str = "(left out for room)\n";

/// On unless `BORG_REWORD=off`.
#[must_use]
pub fn enabled() -> bool {
    !std::env::var("BORG_REWORD").is_ok_and(|v| v.trim().eq_ignore_ascii_case("off"))
}

/// `variants.jsonl` beside a lessons file.
#[must_use]
pub fn beside(lessons: &Path) -> PathBuf {
    lessons.with_file_name(FILE)
}

/// The variants file beside `lessons`, whole: empty when there is none (or it cannot be read), so a
/// store without rewordings reads as one with none.
#[must_use]
pub fn read(lessons: &Path) -> String {
    std::fs::read_to_string(beside(lessons)).unwrap_or_default()
}

// ---------------------------------------------------------------- the file

/// Why an answer gave no variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Void {
    /// The model proposed no candidate (attempt 1: it said it cannot narrow the question).
    NotNarrowed,
    /// Every candidate's question has the old one's content words (`PARAPHRASE`).
    Paraphrase,
    /// The answer is no rewording: not the schema, or only empty questions.
    Unusable,
    /// The candidates were scored and none won (`choose`): the lesson keeps its wording.
    Kept,
}

/// The direction of a candidate wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    /// Asked only in the kind of situation where the risk arises.
    Narrow,
    /// The shared risk behind every case where the point came up.
    Broaden,
    /// The same reach, in the terms of the work where the point comes up.
    ReTerm,
}

impl Direction {
    /// Every direction, in the schema's order.
    pub const ALL: [Direction; 3] = [Direction::Narrow, Direction::Broaden, Direction::ReTerm];

    /// The prompt's and the schema's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Direction::Narrow => "narrow",
            Direction::Broaden => "broaden",
            Direction::ReTerm => "re-term",
        }
    }
}

/// A delivery class's counts on a line (wording_replay.rs `Reach`): labelled deliveries, and how many
/// the stored wording (a) and the candidate (b) reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub n: usize,
    pub a: usize,
    pub b: usize,
    /// Deliveries A reaches and B does not, and the reverse (wording_replay.rs `Reach`).
    pub lost: usize,
    pub gained: usize,
}

/// A wording's score on a line (wording_replay.rs `Score`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scores {
    pub never: Counts,
    pub up: Counts,
    pub extra_b: usize,
    pub lost_b: usize,
}

impl From<&Score> for Scores {
    fn from(s: &Score) -> Self {
        let c = |r: crate::wording_replay::Reach| Counts { n: r.n, a: r.a, b: r.b, lost: r.lost, gained: r.gained };
        Scores { never: c(s.never), up: c(s.up), extra_b: s.extra_b, lost_b: s.lost_b }
    }
}

/// One candidate as a line holds it, borrowed from it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Proposed<'a> {
    pub direction: Direction,
    #[serde(borrow)]
    pub question: Cow<'a, str>,
    #[serde(default, borrow)]
    pub facets: Vec<Text<'a>>,
    #[serde(default, borrow)]
    pub consequence: Cow<'a, str>,
    #[serde(default, borrow)]
    pub why: Cow<'a, str>,
    /// Its score in the training window.
    #[serde(default)]
    pub score: Scores,
}

/// One line of `variants.jsonl` as read, borrowed from it (a string with an escape is copied).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Line<'a> {
    /// The lesson.
    #[serde(borrow)]
    pub id: Cow<'a, str>,
    /// The wording it rewords (`Challenge::ver`).
    #[serde(borrow)]
    pub base: Cow<'a, str>,
    /// The chosen candidate's question; empty for a void.
    #[serde(default, borrow)]
    pub question: Cow<'a, str>,
    /// The chosen candidate's facets; empty for a void and a line of attempt 1.
    #[serde(default, borrow)]
    pub facets: Vec<Text<'a>>,
    #[serde(default, borrow)]
    pub consequence: Cow<'a, str>,
    /// The model's one sentence on what it changed.
    #[serde(default, borrow)]
    pub why: Cow<'a, str>,
    /// The chosen candidate's direction; None for a void and a line of attempt 1.
    #[serde(default)]
    pub direction: Option<Direction>,
    /// The chosen candidate's index in `candidates`; None for a void and a line of attempt 1.
    #[serde(default)]
    pub chosen: Option<usize>,
    /// Every candidate scored, with its score (a variant and `kept`).
    #[serde(default, borrow)]
    pub candidates: Vec<Proposed<'a>>,
    /// The stored wording's score, and the level probe's (a variant and `kept`).
    #[serde(default)]
    pub a: Option<Scores>,
    #[serde(default)]
    pub no_early: Option<Scores>,
    pub ms: i64,
    /// The model the call went to first (runner.rs `Choice::label`).
    #[serde(default, borrow)]
    pub model: Cow<'a, str>,
    /// The call's cost as its CLI reported it (0: none reported).
    #[serde(default)]
    pub usd: f64,
    #[serde(default)]
    pub void: Option<Void>,
    /// The cutoff T of the verdicts the run read (ms); None on a line written before borg recorded it.
    #[serde(default)]
    pub before: Option<i64>,
    /// Whether a copied prefix of the outcome log was left out (`copied_prefix`).
    #[serde(default)]
    pub copied: bool,
    /// The pre-registered attempt that wrote the line: `ATTEMPT` on every line this code writes, 0 on a
    /// line of attempt 1, which recorded none (it does record `before`).
    #[serde(default)]
    pub attempt: u8,
}

/// The attempt this code's lines belong to (reports/wording.md amendment (4)): its search, its prompt
/// and its choice rule. Only its lines settle a wording, give the cutoff, count in the void share and
/// are read back as variants.
pub const ATTEMPT: u8 = 2;

impl Line<'_> {
    /// A void, or a variant with a question.
    fn valid(&self) -> bool {
        self.void.is_some() || !self.question.trim().is_empty()
    }

    /// Whether the line settles its (id, base): a variant, `kept`, or a void the void rule counts. An
    /// `unusable` void (no answer of the schema) does not: the lesson is planned again (asked if stage 1
    /// finds evidence).
    fn settles(&self) -> bool {
        self.void != Some(Void::Unusable)
    }

    /// Whether the line is an answer of attempt 2 (amendment (4)): it says so (`attempt`). A line of
    /// attempt 1 answered another prompt under another rule: it settles no wording for attempt 2
    /// (`plan`, `fits`), gives no cutoff (`recorded`), is no answer of its void share (`tried`) and no
    /// open variant (`open`).
    fn attempt_two(&self) -> bool {
        self.attempt == ATTEMPT
    }

    /// The facets the replay swaps in with the question: Some for a chosen candidate (the whole BM25
    /// group is its), None for a line of attempt 1, whose rewrite kept the stored facets.
    #[must_use]
    pub fn swapped_facets(&self) -> Option<Vec<String>> {
        self.chosen.map(|_| self.facets.iter().map(|f| f.0.clone().into_owned()).collect())
    }
}

/// One candidate as written.
#[derive(Debug, Serialize)]
struct Shown<'a> {
    direction: Direction,
    question: &'a str,
    facets: &'a [String],
    consequence: &'a str,
    why: &'a str,
    score: Scores,
}

/// One line as written.
#[derive(Debug, Default, Serialize)]
struct Written<'a> {
    id: &'a str,
    base: &'a str,
    #[serde(skip_serializing_if = "blank")]
    question: &'a str,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    facets: &'a [String],
    #[serde(skip_serializing_if = "blank")]
    consequence: &'a str,
    #[serde(skip_serializing_if = "blank")]
    why: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    candidates: Vec<Shown<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    a: Option<Scores>,
    #[serde(skip_serializing_if = "Option::is_none")]
    no_early: Option<Scores>,
    ms: i64,
    model: &'a str,
    usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<i64>,
    copied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    void: Option<Void>,
    attempt: Attempt,
}

/// `Written::attempt`: `ATTEMPT` by default, so no line this code writes can leave it out.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(transparent)]
struct Attempt(u8);

impl Default for Attempt {
    fn default() -> Self {
        Attempt(ATTEMPT)
    }
}

fn blank(s: &&str) -> bool {
    s.is_empty()
}

/// Every valid line of `text` (`read`), in file order; a line that does not parse is skipped. O(lines),
/// borrowed.
pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()).filter(Line::valid)
}

/// The open variants by lesson id: the open variant of a lesson is its latest variant (a chosen
/// candidate; not `kept` or another void) whose `base` is the lesson's current wording, `current(id)`
/// (`Challenge::ver`; None for a lesson not in the store). A variant of an older wording is stale and
/// left out. `current` is asked once per id that has lines. O(lines), borrowed: no string is copied.
pub type Rewrites<'a> = HashMap<Cow<'a, str>, Line<'a>>;

/// [`Rewrites`] of `text` (`read`) against each lesson's current wording.
pub fn open<'a>(text: &'a str, mut current: impl FnMut(&str) -> Option<String>) -> Rewrites<'a> {
    let mut vers: HashMap<Cow<'a, str>, Option<String>> = HashMap::new();
    let mut out = Rewrites::new();
    for l in lines(text).filter(|l| l.void.is_none() && l.attempt_two()) {
        let now = vers.entry(l.id.clone()).or_insert_with(|| current(&l.id));
        if now.as_deref() == Some(&*l.base) {
            out.insert(l.id.clone(), l);
        }
    }
    out
}

/// What the rewordings gave so far: variants, `kept` and voids, for the void rule (`VOID_STOP`, the
/// pre-registration's kill rule).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tried {
    pub variants: usize,
    pub kept: usize,
    pub not_narrowed: usize,
    pub paraphrase: usize,
    pub unusable: usize,
}

impl Tried {
    /// The answered lines: variants, `kept` and the voids the void rule counts (an `unusable` void is
    /// no answer).
    #[must_use]
    pub fn answered(self) -> usize {
        self.variants + self.kept + self.void()
    }

    /// The voids the void rule counts: not narrowed and paraphrase.
    #[must_use]
    pub fn void(self) -> usize {
        self.not_narrowed + self.paraphrase
    }

    /// The pre-registered void share: `void` over `answered`; None before any answer.
    #[must_use]
    pub fn void_share(self) -> Option<f64> {
        let n = self.answered();
        (n > 0).then(|| self.void() as f64 / n as f64)
    }
}

/// [`Tried`] of every line of attempt 2 in `text` (`Line::attempt_two`), stale ones included. O(lines).
#[must_use]
pub fn tried(text: &str) -> Tried {
    lines(text).filter(Line::attempt_two).fold(Tried::default(), |mut t, l| {
        match l.void {
            None => t.variants += 1,
            Some(Void::Kept) => t.kept += 1,
            Some(Void::NotNarrowed) => t.not_narrowed += 1,
            Some(Void::Paraphrase) => t.paraphrase += 1,
            Some(Void::Unusable) => t.unusable += 1,
        }
        t
    })
}

/// The measured mean cost of a rewording call of attempt 2 (USD) in `text`, voids included; None before
/// any such call reported one (attempt 1 asked another prompt for one candidate). O(lines).
#[must_use]
pub fn mean_cost(text: &str) -> Option<f64> {
    let costs: Vec<f64> = lines(text).filter(Line::attempt_two).map(|l| l.usd).filter(|u| *u > 0.0).collect();
    (!costs.is_empty()).then(|| costs.iter().sum::<f64>() / costs.len() as f64)
}

// ---------------------------------------------------------------- the flag rule

/// A lesson's (or the store's) verdict counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// Changed, ignored, consequence remains: its point came up.
    pub arisen: u32,
    /// Not arisen: its point never came up.
    pub not_arisen: u32,
}

impl Tally {
    fn add(&mut self, arisen: bool) {
        if arisen {
            self.arisen += 1;
        } else {
            self.not_arisen += 1;
        }
    }

    /// The arisen rate; None without verdicts.
    #[must_use]
    pub fn rate(self) -> Option<f64> {
        let n = self.arisen + self.not_arisen;
        (n > 0).then(|| f64::from(self.arisen) / f64::from(n))
    }
}

/// One judge reason of a lesson's verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct Reason<'a> {
    pub ms: i64,
    pub arisen: bool,
    pub text: Cow<'a, str>,
}

/// A lesson's verdicts before the cutoff: its counts and the judge's reasons, in log order.
#[derive(Debug, Default)]
pub struct Judged<'a> {
    pub tally: Tally,
    pub reasons: Vec<Reason<'a>>,
}

/// The verdicts of a store's outcome log (`verdicts`), borrowed from it.
#[derive(Debug, Default)]
pub struct Evidence<'a> {
    /// Per lesson id, its verdicts before the cutoff.
    pub lessons: HashMap<Cow<'a, str>, Judged<'a>>,
    /// Every lesson's together: θ̄'s counts.
    pub pooled: Tally,
    /// The time of every verdict record counted, the cutoff aside (`split_ms`).
    pub times: Vec<i64>,
}

/// A verdict record as the flag rule reads it: the fields of outcome.rs `Outcome` it needs, `repo`
/// checked as `Outcome` requires it.
#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow)]
    lessons: Vec<Text<'a>>,
    ms: i64,
    #[serde(rename = "repo")]
    _repo: Str,
    #[serde(default, borrow)]
    channel: Cow<'a, str>,
    #[serde(default, borrow)]
    reasons: Vec<Text<'a>>,
}

/// Whether a verdict of `kind` says the lesson's point came up; None for a kind that is no such verdict
/// (an unclear one among them).
fn arisen(kind: &str) -> Option<bool> {
    match kind {
        outcome::CHANGED | outcome::IGNORED | outcome::REMAINS => Some(true),
        outcome::NOT_ARISEN => Some(false),
        _ => None,
    }
}

impl<'a> Evidence<'a> {
    fn add(&mut self, r: Record<'a>, up: bool) {
        let mut reasons = r.reasons.into_iter();
        for id in r.lessons {
            self.pooled.add(up);
            let j = self.lessons.entry(id.0).or_default();
            j.tally.add(up);
            // Aligned with `lessons`: one step per lesson, an empty reason (none given, or erased) kept out.
            if let Some(t) = reasons.next().filter(|t| !t.trim().is_empty()) {
                j.reasons.push(Reason { ms: r.ms, arisen: up, text: t.0 });
            }
        }
    }
}

/// The verdicts of the outcome log `log` after its first `skip` lines (`copied_prefix`), the
/// placebo channel's left out, counted before `before` (all without it); `times` takes every record's
/// time. Each line's `kind` is read first (`jsonl::lead`), so only verdict lines are parsed. O(lines),
/// borrowed.
#[must_use]
pub fn verdicts(log: &str, before: Option<i64>, skip: usize) -> Evidence<'_> {
    let mut e = Evidence::default();
    for line in log.lines().skip(skip) {
        let Some([Scalar::Str(kind)]) = crate::jsonl::lead(line, ["kind"]) else { continue };
        let Some(up) = arisen(&kind) else { continue };
        let Ok(r) = serde_json::from_str::<Record>(line) else { continue };
        if r.channel == outcome::PLACEBO {
            continue;
        }
        e.times.push(r.ms);
        if before.is_none_or(|b| r.ms < b) {
            e.add(r, up);
        }
    }
    e
}

/// What identifies a record across two logs (the Slice 0 rule): kind, session, time, lessons, channel
/// and check.
#[derive(Hash, PartialEq, Eq, Deserialize)]
struct Key<'a> {
    #[serde(borrow)]
    kind: Cow<'a, str>,
    #[serde(borrow)]
    session: Cow<'a, str>,
    #[serde(borrow)]
    lessons: Vec<Text<'a>>,
    ms: i64,
    #[serde(default, borrow)]
    channel: Cow<'a, str>,
    #[serde(default, borrow)]
    check: Cow<'a, str>,
}

/// How many leading lines of the outcome log `log` were copied from the log `other`: the lines up to
/// the last of the leading run of records that are records of `other` too (a line that does not parse
/// neither ends the run nor extends it). O(lines of both), borrowed.
#[must_use]
pub fn copied_prefix(log: &str, other: &str) -> usize {
    let keys: HashSet<Key> = other.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut n = 0;
    for (i, line) in log.lines().enumerate() {
        match serde_json::from_str::<Key>(line) {
            Ok(k) if keys.contains(&k) => n = i + 1,
            Ok(_) => break,
            Err(_) => {}
        }
    }
    n
}

/// The time split's cutoff: the time of the record at `SPLIT` of `times` in time order, so about that
/// share lies before it; None without records. O(n log n).
#[must_use]
pub fn split_ms(times: &[i64]) -> Option<i64> {
    let mut t = times.to_vec();
    t.sort_unstable();
    let at = (SPLIT * t.len() as f64).floor() as usize;
    t.get(at.min(t.len().saturating_sub(1))).copied()
}

/// The cutoff of a run (`cutoff`, `split_of`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Split {
    /// The leading log lines copied from another store's log, left out (`copied_prefix`).
    pub skip: usize,
    /// Only verdicts before it are read; None: every verdict (a log without one).
    pub before: Option<i64>,
}

/// The cutoff `borg debug wording` falls back to without variants (attempt 1's): `before`
/// (`--before`), else the time split of the outcome log `log`'s
/// verdicts (`split_ms`), the leading lines copied from the log `other` (`copied_prefix`) left out
/// either way. O(lines).
#[must_use]
pub fn split_of(log: &str, other: Option<&str>, before: Option<i64>) -> Split {
    let skip = other.map_or(0, |o| copied_prefix(log, o));
    let before = before.or_else(|| split_ms(&verdicts(log, None, skip).times));
    Split { skip, before }
}

/// The cutoff a store's lines record (`Line::before`, `Line::copied`): the one its first rewrite read
/// before, which every later run keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    pub before: i64,
    /// Whether a copied prefix of the outcome log was left out.
    pub copied: bool,
}

/// Why a run's cutoff cannot be taken (`cutoff`).
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CutoffError {
    #[error("{FILE} records the cutoffs {a} and {b}; a store keeps one: remove the lines of one of them")]
    Mixed { a: i64, b: i64 },
    #[error("{FILE} records lines with and without a copied prefix left out; a store keeps one cutoff: remove the lines of one kind")]
    MixedCopied,
    #[error(
        "--before {given} is not the cutoff {recorded} this store's earlier rewrites recorded: a store keeps the cutoff its first rewrite recorded (leave --before out)"
    )]
    Mismatch { given: i64, recorded: i64 },
    #[error(
        "this store's earlier rewrites left a copied prefix of the outcome log out, and --copied-from finds none now: give the --copied-from they used; if that store's log is gone, remove {FILE}'s lines"
    )]
    CopiedMissing,
    #[error("this store's earlier rewrites left no copied prefix out, and --copied-from leaves one out now: leave --copied-from out")]
    CopiedNew,
}

/// The cutoff every line of `variants` (`read`) that records one records, stale lines and voids
/// included: None without such a line; an error when two lines record different ones. O(lines).
pub fn recorded(variants: &str) -> Result<Option<Recorded>, CutoffError> {
    let mut seen: Option<Recorded> = None;
    for l in lines(variants).filter(Line::attempt_two) {
        let Some(before) = l.before else { continue };
        match seen {
            Some(r) if r.before != before => return Err(CutoffError::Mixed { a: r.before.min(before), b: r.before.max(before) }),
            Some(r) if r.copied != l.copied => return Err(CutoffError::MixedCopied),
            _ => seen = Some(Recorded { before, copied: l.copied }),
        }
    }
    Ok(seen)
}

/// Where a run's cutoff came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The store's lines (`recorded`).
    Recorded,
    /// `--before`.
    Given,
    /// The moment of the run.
    Now,
}

/// The cutoff T of a `borg memory reword` run on the outcome log `log` at the moment `now`: the one
/// `recorded` holds, which `given` (`--before`) may only repeat and whose copied prefix the log `other`
/// (`--copied-from`) must match; without one, `given`, else `now`, the leading lines copied from `other`
/// left out either way. O(lines).
pub fn cutoff(log: &str, other: Option<&str>, given: Option<i64>, recorded: Option<Recorded>, now: i64) -> Result<(Split, Source), CutoffError> {
    let skip = other.map_or(0, |o| copied_prefix(log, o));
    let Some(r) = recorded else {
        let source = if given.is_some() { Source::Given } else { Source::Now };
        return Ok((Split { skip, before: Some(given.unwrap_or(now)) }, source));
    };
    if let Some(given) = given.filter(|g| *g != r.before) {
        return Err(CutoffError::Mismatch { given, recorded: r.before });
    }
    match (r.copied, skip > 0) {
        (true, false) => Err(CutoffError::CopiedMissing),
        (false, true) => Err(CutoffError::CopiedNew),
        _ => Ok((Split { skip, before: Some(r.before) }, Source::Recorded)),
    }
}

/// The training window of the cutoff `before`: `[before − TRAIN_DAYS, before)`; everything before now
/// without one.
#[must_use]
pub fn window(before: Option<i64>, now: i64) -> Window {
    let to_ms = before.unwrap_or(now);
    Window { from_ms: to_ms.saturating_sub(TRAIN_DAYS * crate::clock::DAY_MS), to_ms }
}

/// The outcome log of the store directory `dir`, whole; empty when there is none.
#[must_use]
pub fn log_in(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("outcomes.jsonl")).unwrap_or_default()
}

/// P(θ < `theta`) under Beta(1 + a, 1 + n): how sure the verdicts make it that the lesson's arisen rate
/// is below `theta`.
#[must_use]
pub fn p_below(t: Tally, theta: f64) -> f64 {
    crate::memory_export::beta_cdf(1.0 + f64::from(t.arisen), 1.0 + f64::from(t.not_arisen), theta)
}

/// A flagged lesson.
#[derive(Debug, Clone, PartialEq)]
pub struct Flag<'e> {
    pub id: &'e str,
    pub tally: Tally,
    /// P(θ < θ̄).
    pub p: f64,
}

/// The lessons of `e` the flag rule flags (module doc), the surest first, then by id. Empty without
/// verdicts. O(lessons).
#[must_use]
pub fn flagged<'e>(e: &'e Evidence<'_>) -> Vec<Flag<'e>> {
    let Some(theta) = e.pooled.rate() else { return Vec::new() };
    let mut out: Vec<Flag> =
        e.lessons.iter().map(|(id, j)| Flag { id: id.as_ref(), tally: j.tally, p: p_below(j.tally, theta) }).filter(|f| f.p >= FLAG_LEVEL).collect();
    out.sort_by(|a, b| b.p.total_cmp(&a.p).then_with(|| a.id.cmp(b.id)));
    out
}

// ---------------------------------------------------------------- the rewrite

/// The reasons of `reasons` that fit in `room` characters, each as its prompt line (`- <text>`): the
/// arisen ones first (where the rewrite must keep applying), newest first, then the not-arisen ones,
/// newest first, in the room left; within each kind the older are dropped once one does not fit. In
/// time order. O(n log n).
#[must_use]
pub fn fit<'r, 'a>(room: usize, reasons: &'r [Reason<'a>]) -> Vec<&'r Reason<'a>> {
    let mut order: Vec<&Reason> = reasons.iter().collect();
    order.sort_by_key(|r| (!r.arisen, std::cmp::Reverse(r.ms)));
    let (mut left, mut full) = (room, [false; 2]);
    let mut kept: Vec<&Reason> = Vec::with_capacity(order.len());
    for r in order {
        let kind = usize::from(!r.arisen);
        let size = r.text.chars().count() + 3;
        if full[kind] {
            continue;
        }
        if size <= left {
            left -= size;
            kept.push(r);
        } else {
            full[kind] = true;
        }
    }
    kept.sort_by_key(|r| r.ms);
    kept
}

/// One section of the `kept` reasons of a kind: each as `- <text>`; with none kept, `LEFT_OUT` when
/// `all` holds some of the kind (there was no room), else `NONE`.
fn section(out: &mut String, title: &str, kept: &[&Reason], all: &[Reason], arisen: bool) {
    out.push_str(title);
    let mut any = false;
    for r in kept.iter().filter(|r| r.arisen == arisen) {
        out.push_str("- ");
        out.push_str(&r.text);
        out.push('\n');
        any = true;
    }
    if !any {
        out.push_str(if all.iter().any(|r| r.arisen == arisen) { LEFT_OUT } else { NONE });
    }
}

/// A list of the prompt's lesson section: each item as `- <item>`, `(none)` without one.
fn listed(items: &[String]) -> String {
    if items.is_empty() {
        return "(none)".into();
    }
    items.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n")
}

/// The prompt for lesson `c`: the instructions, the lesson (question, facets, situations, consequence,
/// area; no id, repo or scope), its incident, the words its useful cases matched on (`matched`), then the
/// judge's `reasons` of both kinds fitted (`fit`) to `budget` characters for the whole prompt.
#[must_use]
pub fn prompt(c: &Challenge, incident: &str, matched: &[String], reasons: &[Reason], budget: usize) -> String {
    let mut out = format!(
        "{PROMPT}\n\n## Lesson\nquestion: {}\nfacets:\n{}\nsituations:\n{}\nconsequence: {}\narea: {}\n\n## Incident the lesson was learned from\n{incident}{MATCHED}",
        c.question,
        listed(&c.facets),
        listed(&c.situations),
        c.consequence,
        c.area
    );
    if matched.is_empty() {
        out.push_str(NONE);
    } else {
        out.push_str(&matched.join(", "));
        out.push('\n');
    }
    let fixed = out.chars().count() + CAME_UP.chars().count() + NEVER.chars().count() + 2 * NONE.len().max(LEFT_OUT.len());
    let kept = fit(budget.saturating_sub(fixed), reasons);
    section(&mut out, CAME_UP, &kept, reasons, true);
    section(&mut out, NEVER, &kept, reasons, false);
    out
}

fn schema() -> Value {
    let directions: Vec<&str> = Direction::ALL.iter().map(|d| d.name()).collect();
    json!({"type": "object", "additionalProperties": false, "properties": {
        "candidates": {"type": "array", "items": {"type": "object", "additionalProperties": false, "properties": {
            "direction": {"type": "string", "enum": directions}, "question": {"type": "string"},
            "facets": {"type": "array", "items": {"type": "string"}}, "consequence": {"type": "string"}, "why": {"type": "string"}},
            "required": ["direction", "question", "facets", "consequence", "why"]}}},
        "required": ["candidates"]})
}

/// The model's answer.
#[derive(Deserialize)]
struct Answer {
    candidates: Vec<Raw>,
}

/// One candidate as the model gave it.
#[derive(Deserialize)]
struct Raw {
    direction: Direction,
    #[serde(default)]
    question: String,
    #[serde(default)]
    facets: Vec<String>,
    #[serde(default)]
    consequence: String,
    #[serde(default)]
    why: String,
}

/// A candidate kept for scoring: its direction, its wording, and the model's one sentence on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub direction: Direction,
    pub candidate: Candidate,
    pub why: String,
}

/// What an answer gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Reworded {
    /// The candidates to score, at most one per direction, in the answer's order.
    Candidates(Vec<Proposal>),
    Void(Void),
}

/// `text` with its whitespace runs made one space.
fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The content words of a question: queen.rs `words` (tokens of 3+ characters, its filler out), without
/// `QUESTION_WORDS`.
fn content_words(text: &str) -> HashSet<String> {
    crate::queen::words(text).into_iter().filter(|w| !QUESTION_WORDS.contains(&w.as_str())).collect()
}

/// Whether `new` is a paraphrase of `old`: their content words' Jaccard is at least `PARAPHRASE` (two
/// questions without content words are one).
#[must_use]
pub fn paraphrase(old: &str, new: &str) -> bool {
    let (a, b) = (content_words(old), content_words(new));
    let union = a.union(&b).count();
    union == 0 || a.intersection(&b).count() as f64 / union as f64 >= PARAPHRASE
}

/// Why a candidate is dropped before scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dropped {
    Empty,
    Paraphrase,
}

/// The candidate `r` of the lesson asked `question → consequence`, cleaned: dropped when its question is
/// empty or a paraphrase of the old one; its consequence the old one when it gives none; empty facets
/// left out.
fn proposal(question: &str, consequence: &str, r: Raw) -> Result<Proposal, Dropped> {
    let new = clean(&r.question);
    if new.is_empty() {
        return Err(Dropped::Empty);
    }
    if paraphrase(question, &new) {
        return Err(Dropped::Paraphrase);
    }
    let tightened = clean(&r.consequence);
    let consequence = if tightened.is_empty() { clean(consequence) } else { tightened };
    let facets = r.facets.iter().map(|f| clean(f)).filter(|f| !f.is_empty()).collect();
    Ok(Proposal { direction: r.direction, candidate: Candidate { question: new, facets, consequence }, why: clean(&r.why) })
}

/// What the model's answer `v` for the lesson asked `question → consequence` gives: the first candidate
/// of each direction (a later one of the same direction is dropped), without the empty and paraphrased
/// ones (`proposal`); a void when it proposes none (`NotNarrowed`), when every candidate left was a
/// paraphrase (`Paraphrase`), or when it is no answer (`Unusable`: not the schema, or only empty
/// questions).
#[must_use]
pub fn decide(question: &str, consequence: &str, v: Value) -> Reworded {
    let Ok(a) = serde_json::from_value::<Answer>(v) else { return Reworded::Void(Void::Unusable) };
    if a.candidates.is_empty() {
        return Reworded::Void(Void::NotNarrowed);
    }
    let mut seen = HashSet::new();
    let (mut out, mut paraphrased) = (Vec::new(), false);
    for r in a.candidates.into_iter().filter(|r| seen.insert(r.direction)) {
        match proposal(question, consequence, r) {
            Ok(p) => out.push(p),
            Err(d) => paraphrased |= d == Dropped::Paraphrase,
        }
    }
    match (out.is_empty(), paraphrased) {
        (false, _) => Reworded::Candidates(out),
        (true, true) => Reworded::Void(Void::Paraphrase),
        (true, false) => Reworded::Void(Void::Unusable),
    }
}

// ---------------------------------------------------------------- the choice

/// The `never` deliveries a wording cuts: those the stored wording reaches and it does not (by count).
#[must_use]
pub fn never_cut(s: &Score) -> usize {
    s.never.lost
}

/// Whether a wording wins against the stored one (the pre-registered rule): it loses no `up` delivery
/// the stored wording reached (`Reach::lost`, per delivery: a gain elsewhere does not offset it) and
/// cuts at least one `never` delivery the stored wording reached.
#[must_use]
pub fn wins(s: &Score) -> bool {
    s.up.lost == 0 && never_cut(s) >= 1
}

/// Whether the stored wording's score `a` is evidence a choice can stand on (amendment (5), the strict
/// reading of "a replayable came-up delivery"): it reaches at least one `up` delivery in the replay, so
/// a candidate that "loses no up delivery" keeps one.
#[must_use]
pub fn evidence(a: &Score) -> bool {
    a.up.a >= 1
}

/// Whether `a` and `b` name the same channels, in any order.
fn same_channels(a: &[Channel], b: &[Channel]) -> bool {
    a.iter().copied().collect::<std::collections::BTreeSet<_>>() == b.iter().copied().collect()
}

/// The candidate of `ls` the rule chooses: among the winners (`wins`), the most `never` cut, then the
/// fewest added unlabelled reaches (`extra_b`), then the first; None without a winner (A is kept).
#[must_use]
pub fn choose(ls: &LessonScores) -> Option<usize> {
    ls.candidates.iter().enumerate().filter(|(_, s)| wins(s)).min_by_key(|(i, s)| (std::cmp::Reverse(never_cut(s)), s.extra_b, *i)).map(|(i, _)| i)
}

// ---------------------------------------------------------------- the run

/// One lesson to reword.
#[derive(Debug, Clone)]
pub struct Job<'a> {
    pub lesson: &'a Challenge,
    /// Its current wording (`Challenge::ver`).
    pub base: String,
    pub prompt: String,
    /// The words its useful deliveries matched on (stage 1, `LessonScores::matched`), for a prompt read
    /// again after an erase.
    pub matched: Vec<String>,
}

/// Why one rewording wrote nothing. Nothing settles the lesson's wording then: the next run plans it
/// again, and stage 1 decides afresh whether it is asked (it is asked again, at one more call, only when
/// stage 1 finds evidence again). What to do differs by kind (`advice`).
#[derive(Debug, thiserror::Error)]
pub enum RewordError {
    #[error("no answer from the model")]
    NoAnswer,
    /// Not asked: the model failed `runner::MAX_FAILURES` times before any answer, so the run stopped
    /// asking (`Run::given_up`).
    #[error("not asked: the model failed {} times without an answer, so the run stopped asking", crate::runner::MAX_FAILURES)]
    GaveUp,
    #[error("the replay could not score the candidates: {0}")]
    Score(#[source] Arc<ReplayError>),
    /// No score for the candidates, or a score for another wording than the one asked about.
    #[error("the replay gave no score for the candidates of the wording asked about")]
    Unscored,
    /// Stage 2's replay judged other channels than stage 1's (or none): its scores are not on the
    /// evidence the lesson was asked on.
    #[error("the replay judged other channels than stage 1: nothing written")]
    Judged,
    /// Stage 2's replay no longer reaches a "came up" delivery of the stored wording (`evidence`).
    #[error("the stored wording has no replayable \"came up\" delivery any more: nothing written")]
    NoEvidence,
    #[error(transparent)]
    Fence(#[from] crate::fence::FenceError),
    #[error("cannot encode the line: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("cannot append to {}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl RewordError {
    /// What to do about the failure, as the next run treats the lesson: it writes nothing for it now, so
    /// the next run plans it again and stage 1 decides afresh whether to ask it.
    #[must_use]
    pub fn advice(&self) -> &'static str {
        use crate::fence::FenceError;
        match self {
            RewordError::NoAnswer | RewordError::GaveUp => {
                "re-run once the model answers (quota, login, network): the next run asks it again if stage 1 still finds evidence"
            }
            RewordError::Score(_) => {
                "re-run to score again: stage 1 replays first, so a replay that still fails stops that run before any call; fix what the error names"
            }
            RewordError::Unscored => {
                "the replay scored another wording (it changed during the run) or not every candidate: the next run looks at its current wording, and stage 1 decides afresh whether to ask it"
            }
            RewordError::Judged => "the next run looks at it again: stage 1 judges the channels afresh and asks it only on evidence there",
            RewordError::NoEvidence => "the next run looks at it again: stage 1 decides afresh, usually finds no evidence then, and does not ask it",
            RewordError::Fence(FenceError::Erasing { .. } | FenceError::Busy { .. }) => {
                "re-run once the erase or the other writer is done: the next run asks it again if stage 1 still finds evidence"
            }
            RewordError::Fence(FenceError::Io { .. }) => "fix the lock file the error names (permissions, disk), then re-run",
            RewordError::Fence(FenceError::Upgrade { .. }) | RewordError::Encode(_) => {
                "a bug in borg: please report it; a re-run asks it again if stage 1 still finds evidence"
            }
            RewordError::Write { .. } => {
                "fix the file the error names (permissions, disk space), then re-run: the next run asks it again if stage 1 still finds evidence"
            }
        }
    }
}

/// What one rewording did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    /// A candidate was chosen and written.
    Chosen(Direction),
    /// A void (`kept` among them) was written.
    Void(Void),
    /// Its lesson was erased, gone or reworded before the call: not asked, nothing written.
    Erased,
    /// An erase came while the model answered or the replay scored and changed the prompt: the answer
    /// is dropped, nothing written.
    Dropped,
    /// A concurrent run settled the wording first, or recorded another cutoff (`fits` refused): nothing
    /// written.
    Raced,
}

/// What `fill` did.
#[derive(Debug, Default)]
pub struct Report {
    /// The variants written, by the chosen candidate's direction.
    pub chosen: BTreeMap<Direction, usize>,
    /// The lessons the model was asked about: a call made, answered or not (not one erased before it,
    /// nor one left unasked once the run gave up).
    pub asked: usize,
    pub kept: usize,
    pub not_narrowed: usize,
    pub paraphrase: usize,
    pub unusable: usize,
    /// Lessons erased, gone or reworded before their call: not asked.
    pub erased: usize,
    /// Answers dropped because an erase changed their prompt meanwhile.
    pub dropped: usize,
    /// Answers a concurrent run raced (`Done::Raced`).
    pub raced: usize,
    /// The level probe ("never delivered early") over the lessons whose scored line was written: how
    /// many it would win for (`wins`), and of how many. Reported, never chosen.
    pub probe_wins: usize,
    pub probe_of: usize,
    /// The lessons nothing was written for because of an error, with it: a call without an answer, a
    /// lesson never asked once the run gave up (`RewordError::GaveUp`), stage 2's refusals (`settle`), a
    /// fence or write error.
    pub failed: Vec<(String, RewordError)>,
    /// Every answer's cost, a dropped or unwritten one's too.
    pub cost_usd: f64,
}

impl Report {
    fn count(&mut self, done: Done) {
        match done {
            Done::Chosen(d) => *self.chosen.entry(d).or_default() += 1,
            Done::Void(Void::Kept) => self.kept += 1,
            Done::Void(Void::NotNarrowed) => self.not_narrowed += 1,
            Done::Void(Void::Paraphrase) => self.paraphrase += 1,
            Done::Void(Void::Unusable) => self.unusable += 1,
            Done::Erased => self.erased += 1,
            Done::Dropped => self.dropped += 1,
            Done::Raced => self.raced += 1,
        }
    }

    /// The variants written.
    #[must_use]
    pub fn written(&self) -> usize {
        self.chosen.values().sum()
    }
}

/// The replay that scores wordings (wording_replay.rs `score`): the store directory, the training
/// window, and each lesson's candidates (an empty list scores the stored wording alone). Injected, so
/// a test scores without a replay.
pub type Scorer<'a> = &'a dyn Fn(&Path, Window, &HashMap<String, Probed>) -> Result<Scored, ReplayError>;

/// One `fill` run: the store, what each of its lines records, and what its prompts were read after.
#[derive(Debug, Clone)]
pub struct Batch<'a> {
    pub lessons: &'a Path,
    /// The cutoff T the plan read the verdicts before, and the copied prefix it left out; on every line,
    /// and for a prompt read again (`prompts_now`).
    pub split: Split,
    /// The training window the candidates are scored in (`window`).
    pub window: Window,
    /// The whole prompt's characters (`budget`).
    pub room: usize,
    pub now: i64,
    /// The model the calls go to first (runner.rs `Choice::label`).
    pub model: &'a str,
    /// The erases as they were before the plan read the store (`Erased::current_beside`).
    pub erased: Arc<Erased>,
    /// Stage 1's judged channels: stage 2 writes a scored line only on the same ones (`settle`).
    pub judged: Vec<Channel>,
}

impl Batch<'_> {
    /// The store directory.
    fn home(&self) -> &Path {
        self.lessons.parent().unwrap_or_else(|| Path::new("."))
    }
}

/// A run's prompts and the erases they were read after.
struct Prompts {
    erased: Arc<Erased>,
    /// None: the plan's (`Job::prompt`); else read again after an erase (`prompts_now`), by lesson id.
    again: Option<HashMap<String, String>>,
}

/// The prompt of `c` from the verdicts `e`, the episodes `episodes` (`prompt`, its incident from cues.rs
/// `incident_of`) and its matched words, in `room` characters.
fn prompt_of(c: &Challenge, e: &Evidence, episodes: &HashMap<String, learn::Episode>, matched: &[String], room: usize) -> String {
    let reasons = e.lessons.get(c.id.as_str()).map_or(&[][..], |j| j.reasons.as_slice());
    prompt(c, &crate::cues::incident_of(&c.episodes, episodes), matched, reasons, room)
}

/// The prompts of `jobs` as the store reads now, with the erases they were read after: read under the
/// store's write fence (fence.rs), so no erase runs during the read. A job whose lesson is gone or has
/// another wording now gets none. The plan's copied prefix (`Split::skip`) still holds: an erase never
/// removes an outcome line, it only rewrites one. O(lessons + log lines + episodes) per read, with the log and the
/// lessons read whole: a run reads them once at its plan and once more per erase that lands during it
/// (`Run::prompt`), never per call.
fn prompts_now(b: &Batch, jobs: &[Job]) -> Result<Prompts, crate::fence::FenceError> {
    let _fence = crate::fence::around(b.lessons)?;
    let erased = Erased::current_beside(b.lessons);
    let log = std::fs::read_to_string(outcome::path_beside(b.lessons)).unwrap_or_default();
    let e = verdicts(&log, b.split.before, b.split.skip);
    let all = current(b.lessons);
    let episodes = learn::episodes_of(&b.lessons.with_file_name("episodes.jsonl"));
    let by_id: HashMap<&str, &Challenge> = all.iter().map(|c| (c.id.as_str(), c)).collect();
    let again = jobs
        .iter()
        .filter_map(|j| {
            let c = by_id.get(j.lesson.id.as_str()).filter(|c| c.ver() == j.base)?;
            Some((j.lesson.id.clone(), prompt_of(c, &e, &episodes, &j.matched, b.room)))
        })
        .collect();
    Ok(Prompts { erased, again: Some(again) })
}

/// A prompt to send, and the erases it was read after.
type Ready<'j> = (Cow<'j, str>, Arc<Erased>);

/// Whether `a` and `b` are the same erases: one read, or two reads that found the same (two threads that
/// miss `Erased::current`'s cache at once read the same files into two values). O(erased ids).
fn same(a: &Arc<Erased>, b: &Arc<Erased>) -> bool {
    Arc::ptr_eq(a, b) || **a == **b
}

/// An answer waiting for its score, and the erases its prompt was read after.
struct Asked<'a> {
    job: &'a Job<'a>,
    /// The prompt sent: an answer is kept after an erase only when the store still gives it (`unchanged`).
    prompt: String,
    answer: Reworded,
    read_after: Arc<Erased>,
    usd: f64,
}

/// The asking of one `fill` run, shared by its workers.
struct Run<'a> {
    batch: &'a Batch<'a>,
    jobs: &'a [Job<'a>],
    ask: Ask<'a>,
    prompts: Mutex<Prompts>,
    next: AtomicUsize,
    failures: AtomicUsize,
    successes: AtomicUsize,
    asked: Mutex<Vec<Asked<'a>>>,
    out: Mutex<Report>,
}

impl<'a> Run<'a> {
    fn lock(&self) -> std::sync::MutexGuard<'_, Report> {
        self.out.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// After `runner::MAX_FAILURES` failures of the model without a success, the run stops asking. An
    /// answer later dropped for an erase is a success: the model answered.
    fn given_up(&self) -> bool {
        self.failures.load(Ordering::SeqCst) >= crate::runner::MAX_FAILURES && self.successes.load(Ordering::SeqCst) == 0
    }

    fn work(&self) {
        loop {
            let i = self.next.fetch_add(1, Ordering::SeqCst);
            let Some(job) = self.jobs.get(i) else { break };
            if self.given_up() {
                self.lock().failed.push((job.lesson.id.clone(), RewordError::GaveUp));
                continue;
            }
            let got = self.ask_one(job);
            self.record(job, got);
        }
    }

    /// `job`'s prompt as the store reads after the latest erase, and the erases it was read after; None
    /// when its lesson is erased, gone or reworded. A look at the erases (two stats when unchanged); when
    /// one came since the prompts were read, they are all read again (`prompts_now`).
    fn prompt<'j>(&self, job: &'j Job) -> Result<Option<Ready<'j>>, RewordError> {
        let now = Erased::current_beside(self.batch.lessons);
        let mut g = self.prompts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !same(&g.erased, &now) {
            *g = prompts_now(self.batch, self.jobs)?;
        }
        if g.erased.lessons.contains(&job.lesson.id) {
            return Ok(None);
        }
        let prompt = match &g.again {
            None => Cow::Borrowed(job.prompt.as_str()),
            Some(again) => match again.get(&job.lesson.id) {
                Some(p) => Cow::Owned(p.clone()),
                None => return Ok(None),
            },
        };
        Ok(Some((prompt, Arc::clone(&g.erased))))
    }

    /// Asks for `job`'s candidates: None when its lesson is erased, gone or reworded (not asked).
    fn ask_one(&self, job: &'a Job<'a>) -> Result<Option<Asked<'a>>, RewordError> {
        let Some((prompt, read_after)) = self.prompt(job)? else { return Ok(None) };
        let (v, cost) = (self.ask)(&prompt, &schema()).ok_or(RewordError::NoAnswer)?;
        let answer = decide(&job.lesson.question, &job.lesson.consequence, v);
        Ok(Some(Asked { job, prompt: prompt.into_owned(), answer, read_after, usd: cost.unwrap_or(0.0) }))
    }

    fn record(&self, job: &Job, got: Result<Option<Asked<'a>>, RewordError>) {
        match got {
            Ok(Some(a)) => {
                self.successes.fetch_add(1, Ordering::SeqCst);
                let mut out = self.lock();
                out.cost_usd += a.usd;
                out.asked += 1;
                drop(out);
                self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(a);
            }
            Ok(None) => self.lock().count(Done::Erased),
            Err(e) => {
                let called = matches!(e, RewordError::NoAnswer);
                if called {
                    self.failures.fetch_add(1, Ordering::SeqCst);
                }
                let mut out = self.lock();
                out.asked += usize::from(called);
                out.failed.push((job.lesson.id.clone(), e));
            }
        }
    }
}

/// Whether an answer for `job` read at the cutoff `split` may join the lines `variants` as they are
/// now, read under the append fence: they record no other cutoff (a concurrent run's) and no line of
/// attempt 2 settles its (id, base) yet. Otherwise the answer is dropped, so a store keeps one cutoff and one
/// answer per wording whatever runs at once. O(lines).
fn fits(variants: &str, job: &Job, split: &Split) -> bool {
    let one_cutoff = match recorded(variants) {
        Ok(None) => true,
        Ok(Some(r)) => Some(r.before) == split.before && r.copied == (split.skip > 0),
        Err(_) => false,
    };
    one_cutoff && !lines(variants).any(|l| l.id == job.lesson.id.as_str() && l.base == job.base.as_str() && l.settles() && l.attempt_two())
}

/// What a line says of an answer: a void, or its candidates with their scores and the one chosen.
#[derive(Debug, Clone, Copy)]
enum Settled<'j> {
    Void(Void),
    Scored { proposals: &'j [Proposal], scores: &'j LessonScores, chosen: Option<usize> },
}

/// The line of `s`, the answer for `job` in the run `b`.
fn written<'j>(job: &'j Job, s: Settled<'j>, b: &'j Batch, usd: f64) -> Written<'j> {
    let mut w =
        Written { id: &job.lesson.id, base: &job.base, ms: b.now, model: b.model, usd, before: b.split.before, copied: b.split.skip > 0, ..Written::default() };
    match s {
        Settled::Void(v) => w.void = Some(v),
        Settled::Scored { proposals, scores, chosen } => scored_into(&mut w, proposals, scores, chosen),
    }
    w
}

/// `w` with the candidates `proposals` and their `scores`, and the chosen one's wording on top (`kept`
/// without one).
fn scored_into<'j>(w: &mut Written<'j>, proposals: &'j [Proposal], scores: &LessonScores, chosen: Option<usize>) {
    w.candidates = proposals.iter().zip(&scores.candidates).map(|(p, sc)| shown(p, sc)).collect();
    (w.a, w.no_early) = (Some(Scores::from(&scores.a)), Some(Scores::from(&scores.no_early)));
    match chosen.and_then(|i| proposals.get(i).map(|p| (i, p))) {
        Some((i, p)) => {
            (w.question, w.facets, w.consequence, w.why) = (&p.candidate.question, &p.candidate.facets, &p.candidate.consequence, &p.why);
            (w.direction, w.chosen) = (Some(p.direction), Some(i));
        }
        None => w.void = Some(Void::Kept),
    }
}

/// A candidate as its line shows it.
fn shown<'p>(p: &'p Proposal, s: &Score) -> Shown<'p> {
    Shown {
        direction: p.direction,
        question: &p.candidate.question,
        facets: &p.candidate.facets,
        consequence: &p.candidate.consequence,
        why: &p.why,
        score: Scores::from(s),
    }
}

/// What the answer `a` settles to, its candidates scored in `scored` (stage 2) on stage 1's judged
/// channels `judged`: a void as answered; the candidates with their scores and `choose`'s pick. An error,
/// so nothing is written and the next run looks at the lesson again (stage 1 decides afresh whether to
/// ask it), when the replay failed, scored them not or for another wording than `Job::base`
/// (`Unscored`), judged other channels than stage 1 or none (`Judged`), or no longer reaches a "came up"
/// delivery of the stored wording (`NoEvidence`). `append` reads the error only after its erase and race
/// checks: an answer an erase dropped or a concurrent run raced is that, not a failure.
fn settle<'j>(a: &'j Asked, scored: &'j Result<Scored, Arc<ReplayError>>, judged: &[Channel]) -> Result<Settled<'j>, RewordError> {
    let proposals = match &a.answer {
        Reworded::Void(v) => return Ok(Settled::Void(*v)),
        Reworded::Candidates(ps) => ps.as_slice(),
    };
    let scored = scored.as_ref().map_err(|e| RewordError::Score(Arc::clone(e)))?;
    let scores = scored.lessons.get(&a.job.lesson.id).filter(|s| s.base == a.job.base && s.candidates.len() == proposals.len()).ok_or(RewordError::Unscored)?;
    if scored.judged.is_empty() || !same_channels(&scored.judged, judged) {
        return Err(RewordError::Judged);
    }
    if !evidence(&scores.a) {
        return Err(RewordError::NoEvidence);
    }
    Ok(Settled::Scored { proposals, scores, chosen: choose(scores) })
}

/// Whether the prompt `a` was answered from is the one the store gives now, after the erases `now`:
/// then an erase that came since took nothing the prompt, and so the answer, held. The prompts are read
/// again (`prompts_now`) once per change of the erases and kept in `fresh`.
fn unchanged(b: &Batch, jobs: &[Job], a: &Asked, now: &Arc<Erased>, fresh: &mut Option<Prompts>) -> Result<bool, RewordError> {
    if fresh.as_ref().is_none_or(|p| !same(&p.erased, now)) {
        *fresh = Some(prompts_now(b, jobs)?);
    }
    let again = fresh.as_ref().and_then(|p| p.again.as_ref()).and_then(|m| m.get(&a.job.lesson.id));
    Ok(again.is_some_and(|p| *p == a.prompt))
}

/// Appends the line of `s` (`settle`'s) for the answer `a` under the store's write fence, unless an
/// erase came since its prompt was read (by id or by text, the scoring included) that changed the prompt
/// (`unchanged`: the prompt, and so the answer, may hold what it took: `Dropped`, the next run looks at
/// the lesson again), or `fits` refuses it (a concurrent run's line: `Raced`). Both are checked before
/// `s`'s error: a lesson erased while the model answered leaves the replay no evidence of it, and is
/// dropped, not failed.
fn append(b: &Batch, jobs: &[Job], a: &Asked, s: Result<Settled, RewordError>, fresh: &mut Option<Prompts>) -> Result<Done, RewordError> {
    let file = beside(b.lessons);
    let _fence = crate::fence::around(&file)?;
    let now = Erased::current_beside(b.lessons);
    if !same(&a.read_after, &now) && !unchanged(b, jobs, a, &now, fresh)? {
        return Ok(Done::Dropped);
    }
    if !fits(&read(b.lessons), a.job, &b.split) {
        return Ok(Done::Raced);
    }
    let w = written(a.job, s?, b, a.usd);
    learn::append_line(&file, &serde_json::to_string(&w)?).map_err(|source| RewordError::Write { path: file.clone(), source })?;
    Ok(w.direction.map_or(Done::Void(w.void.unwrap_or(Void::Unusable)), Done::Chosen))
}

/// The candidates of every answer in `asked`, by lesson id, for one replay.
fn wanted(asked: &[Asked]) -> HashMap<String, Probed> {
    asked
        .iter()
        .filter_map(|a| match &a.answer {
            Reworded::Candidates(ps) => {
                Some((a.job.lesson.id.clone(), Probed { base: a.job.base.clone(), candidates: ps.iter().map(|p| p.candidate.clone()).collect() }))
            }
            Reworded::Void(_) => None,
        })
        .collect()
}

/// Rewords `jobs` for the run `b`: `workers` model calls at a time, then one replay (`score`) of every
/// answer's candidates in the training window, then one line appended to `variants.jsonl` per answer (a
/// chosen candidate, `kept`, or a void). O(jobs) calls and one replay.
pub fn fill(b: &Batch, jobs: &[Job], ask: Ask, score: Scorer, workers: usize) -> Report {
    let run = Run {
        batch: b,
        jobs,
        ask,
        prompts: Mutex::new(Prompts { erased: Arc::clone(&b.erased), again: None }),
        next: AtomicUsize::new(0),
        failures: AtomicUsize::new(0),
        successes: AtomicUsize::new(0),
        asked: Mutex::new(Vec::new()),
        out: Mutex::new(Report::default()),
    };
    std::thread::scope(|s| {
        for _ in 0..workers.max(1).min(jobs.len()) {
            s.spawn(|| run.work());
        }
    });
    let asked = run.asked.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut report = run.out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    let candidates = wanted(&asked);
    let scored = if candidates.is_empty() { Ok(Scored::default()) } else { score(b.home(), b.window, &candidates).map_err(Arc::new) };
    let mut fresh = None;
    for a in &asked {
        let s = settle(a, &scored, &b.judged);
        let probe = match &s {
            Ok(Settled::Scored { scores, .. }) => Some(wins(&scores.no_early)),
            _ => None,
        };
        match append(b, jobs, a, s, &mut fresh) {
            Ok(done) => {
                if let (Some(won), Done::Chosen(_) | Done::Void(Void::Kept)) = (probe, done) {
                    report.probe_of += 1;
                    report.probe_wins += usize::from(won);
                }
                report.count(done);
            }
            Err(e) => report.failed.push((a.job.lesson.id.clone(), e)),
        }
    }
    report
}

/// The lessons a run may reword: the store's current lessons (erased ones never load), without
/// tombstones (moved, withdrawn) and empty questions.
fn current(lessons: &Path) -> Vec<Challenge> {
    let mut all = crate::conscience::load_unweighted(lessons, None);
    all.retain(|c| !c.question.trim().is_empty() && c.question != crate::reach::MOVED && c.reach != crate::reach::PERSONAL);
    all
}

/// The judge's measured effective length (judge_length.rs) of the judge this environment runs: the
/// whole prompt's characters a rewording call may take.
fn budget() -> usize {
    let judge = crate::hook::judge_model(&std::env::var("BORG_PREDICT_MODEL").unwrap_or_default());
    crate::judge_length::length(&crate::notes::state_dir(), &judge).chars
}

/// Where a flagged lesson stands in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// A line settles its current wording (`Line::settles`): not asked again.
    Settled,
    /// No "came up" delivery on a judged channel in the training window that its stored wording reaches
    /// in the replay (`evidence`), or no judged channel: not asked, nothing written, looked at again next
    /// run.
    NoEvidence,
    /// To ask.
    Ask,
}

/// A flagged lesson of the store, its current wording, and where it stands.
#[derive(Debug, Clone)]
struct Row<'a> {
    flag: Flag<'a>,
    lesson: &'a Challenge,
    base: String,
    state: State,
}

/// The flagged lessons of `flags` that are current lessons of the store, each `Settled` when a line of
/// attempt 2 settles its current wording already (`Line::settles`, `Line::attempt_two`), else `Ask`
/// (until stage 1, `sift`). O(flags + lines).
fn plan<'a>(lessons: &'a [Challenge], flags: Vec<Flag<'a>>, variants: &str) -> Vec<Row<'a>> {
    let by_id: HashMap<&str, &Challenge> = lessons.iter().map(|c| (c.id.as_str(), c)).collect();
    let had: HashSet<(Cow<str>, Cow<str>)> = lines(variants).filter(|l| l.settles() && l.attempt_two()).map(|l| (l.id, l.base)).collect();
    flags
        .into_iter()
        .filter_map(|flag| {
            let lesson = by_id.get(flag.id).copied()?;
            let base = lesson.ver();
            let done = had.contains(&(Cow::Borrowed(lesson.id.as_str()), Cow::Borrowed(base.as_str())));
            Some(Row { flag, lesson, base, state: if done { State::Settled } else { State::Ask } })
        })
        .collect()
}

/// Stage 1 (0 tokens): the stored wording of every lesson of `rows` still to ask, scored over `window`
/// in the store `home`; None when there is none (no replay).
///
/// # Errors
/// The replay's.
fn stage1(home: &Path, window: Window, rows: &[Row], score: Scorer) -> Result<Option<Scored>, ReplayError> {
    let ask: HashMap<String, Probed> =
        rows.iter().filter(|r| r.state == State::Ask).map(|r| (r.lesson.id.clone(), Probed { base: r.base.clone(), candidates: Vec::new() })).collect();
    if ask.is_empty() {
        return Ok(None);
    }
    score(home, window, &ask).map(Some)
}

/// Marks each lesson of `rows` still to ask `NoEvidence` when `scored` judges no channel, scored it for
/// another wording than its current one, or its stored wording reaches no "came up" delivery of it on a
/// judged one (`evidence`).
fn sift(rows: &mut [Row], scored: &Scored) {
    for r in rows.iter_mut().filter(|r| r.state == State::Ask) {
        if scored.judged.is_empty() || scored.lessons.get(&r.lesson.id).is_none_or(|l| l.base != r.base || !evidence(&l.a)) {
            r.state = State::NoEvidence;
        }
    }
}

/// The jobs of the lessons of `rows` to ask, each prompt from the verdicts `e`, the episodes and the
/// lesson's matched words in `scored`, in `room` characters.
fn jobs<'a>(rows: &[Row<'a>], scored: Option<&Scored>, e: &Evidence, episodes: &HashMap<String, learn::Episode>, room: usize) -> Vec<Job<'a>> {
    rows.iter()
        .filter(|r| r.state == State::Ask)
        .map(|r| {
            let matched = scored.and_then(|s| s.lessons.get(&r.lesson.id)).map(|l| l.matched.clone()).unwrap_or_default();
            Job { lesson: r.lesson, base: r.base.clone(), prompt: prompt_of(r.lesson, e, episodes, &matched, room), matched }
        })
        .collect()
}

// ---------------------------------------------------------------- the command

pub const USAGE: &str = "usage: borg memory reword [--apply] [--before MS] [--store DIR] [--dir DIR] [--copied-from DIR] [--jobs N]";

/// The parsed arguments.
#[derive(Debug, Default, PartialEq)]
struct Args<'a> {
    apply: bool,
    store: Option<&'a str>,
    dir: Option<&'a str>,
    copied_from: Option<&'a str>,
    before: Option<i64>,
    jobs: Option<usize>,
}

/// A usage error.
#[derive(Debug, PartialEq, thiserror::Error)]
enum ArgsError {
    #[error("{0} wants a value")]
    Missing(String),
    #[error("{0} wants a number, not {1}")]
    Number(String, String),
    #[error("unknown argument {0}")]
    Unknown(String),
}

fn number<T: std::str::FromStr>(flag: &str, v: &str) -> Result<T, ArgsError> {
    v.parse().map_err(|_| ArgsError::Number(flag.into(), v.into()))
}

/// The flags that take a value.
const VALUED: [&str; 5] = ["--store", "--dir", "--copied-from", "--before", "--jobs"];

impl<'a> Args<'a> {
    /// Sets the value flag `flag` (one of `VALUED`).
    fn set(&mut self, flag: &str, v: &'a str) -> Result<(), ArgsError> {
        match flag {
            "--store" => self.store = Some(v),
            "--dir" => self.dir = Some(v),
            "--copied-from" => self.copied_from = Some(v),
            "--before" => self.before = Some(number(flag, v)?),
            _ => self.jobs = Some(number(flag, v)?),
        }
        Ok(())
    }
}

fn parse<'a>(args: &[&'a str]) -> Result<Args<'a>, ArgsError> {
    let mut a = Args::default();
    let mut it = args.iter().copied();
    while let Some(w) = it.next() {
        if w == "--apply" {
            a.apply = true;
        } else if VALUED.contains(&w) {
            a.set(w, it.next().ok_or_else(|| ArgsError::Missing(w.into()))?)?;
        } else {
            return Err(ArgsError::Unknown(w.into()));
        }
    }
    Ok(a)
}

/// Why no store is routed.
#[derive(Debug, thiserror::Error)]
enum StoreError {
    #[error("invalid collectives config ({0}); everything is off")]
    Config(#[from] crate::collective::ConfigError),
    #[error("off: {0} belongs to no collective (--store names a store)")]
    Off(String),
}

/// The lessons file: `--store` (a store directory, or its lessons file; a copy of a store works), else
/// the store of the collective `--dir` (default: the working directory) routes to, as `borg memory`'s
/// other verbs pick it.
fn store_of(a: &Args) -> Result<PathBuf, StoreError> {
    if let Some(s) = a.store {
        let p = PathBuf::from(s);
        return Ok(if p.is_dir() { p.join("lessons.jsonl") } else { p });
    }
    let dir = a.dir.map_or_else(|| std::env::current_dir().unwrap_or_default(), PathBuf::from);
    let cwd = std::path::absolute(&dir).unwrap_or(dir).display().to_string();
    let cfg = crate::collective::load()?;
    match crate::collective::route(cfg.as_ref(), &cwd, &learn::home()) {
        crate::collective::Route::Collective { home, .. } => Ok(home.join("lessons.jsonl")),
        crate::collective::Route::Off => Err(StoreError::Off(cwd)),
    }
}

/// A model call made for the store in the given directory: its `model_call` event goes to that store's
/// statistics (learn.rs `ask_model_in`), a copy's to the copy.
pub type AskIn<'a> = &'a (dyn Fn(&Path, &str, &Value) -> Option<(Value, Option<f64>)> + Sync);

/// `borg memory reword [--apply] [--before MS] [--store DIR] [--dir DIR] [--copied-from DIR] [--jobs
/// N]`: the flagged lessons, the evidence the replay finds for them and the cost of asking (a dry run),
/// or with `--apply` their candidates, scored, and the choice. The exit code: 2 for a usage error or no
/// lessons, 1 when no store is routed, its cutoff is refused (`cutoff`), the replay fails or a rewording
/// failed.
pub fn main(args: &[&str], ask: AskIn) -> i32 {
    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("borg memory reword: {e}\n{USAGE}");
            return 2;
        }
    };
    if !enabled() {
        println!("borg memory reword: off (BORG_REWORD=off): nothing asked, nothing written");
        return 0;
    }
    let lessons = match store_of(&a) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("borg memory reword: {e}");
            return 1;
        }
    };
    if !lessons.is_file() {
        eprintln!("borg memory reword: no lessons at {}", lessons.display());
        return 2;
    }
    let model = crate::hook::judge_model(&std::env::var("BORG_LEARN_MODEL").unwrap_or_default());
    let env = Env { ask, score: &crate::wording_replay::score, room: budget(), now: learn::now_ms(), model: &model };
    run(&lessons, &a, &env)
}

/// What a run takes from its environment: the model call, the replay, the prompt budget, the moment and
/// the model's label.
struct Env<'a> {
    ask: AskIn<'a>,
    score: Scorer<'a>,
    room: usize,
    now: i64,
    model: &'a str,
}

/// The command on the lessons file `lessons`.
fn run(lessons: &Path, a: &Args, env: &Env) -> i32 {
    // Before any read: an erase from here on shows as a change (`Run::prompt`).
    let erased = Erased::current_beside(lessons);
    let log = std::fs::read_to_string(outcome::path_beside(lessons)).unwrap_or_default();
    let other = a.copied_from.map(|d| log_in(Path::new(d)));
    let variants = read(lessons);
    let (split, source) = match recorded(&variants).and_then(|r| cutoff(&log, other.as_deref(), a.before, r, env.now)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("borg memory reword: {}: {e}", lessons.display());
            return 1;
        }
    };
    let window = window(split.before, env.now);
    let home = lessons.parent().unwrap_or_else(|| Path::new("."));
    let evidence = verdicts(&log, split.before, split.skip);
    let all = current(lessons);
    let mut rows = plan(&all, flagged(&evidence), &variants);
    let scored = match stage1(home, window, &rows, env.score) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("borg memory reword: {}: the replay failed: {e}", lessons.display());
            return 1;
        }
    };
    if let Some(s) = &scored {
        sift(&mut rows, s);
    }
    let episodes = learn::episodes_of(&lessons.with_file_name("episodes.jsonl"));
    let jobs = jobs(&rows, scored.as_ref(), &evidence, &episodes, env.room);
    print!("{}", header(lessons, (split, source, window), &evidence, &rows, all.len()));
    print!("{}", judged_line(scored.as_ref()));
    if !a.apply {
        println!("{}", estimate(&jobs, &variants));
        return 0;
    }
    let here = |prompt: &str, schema: &Value| (env.ask)(home, prompt, schema);
    let judged = scored.as_ref().map(|s| s.judged.clone()).unwrap_or_default();
    let batch = Batch { lessons, split, window, room: env.room, now: env.now, model: env.model, erased, judged };
    let r = fill(&batch, &jobs, &here, env.score, a.jobs.unwrap_or(crate::runner::JOBS));
    let code = applied(&r);
    println!("{}", void_line(tried(&read(lessons))));
    code
}

/// The dry run's and `--apply`'s first lines: the cutoff T and where it came from, the training window,
/// the counts behind θ̄, and each flagged lesson with where it stands.
fn header(lessons: &Path, (split, source, w): (Split, Source, Window), e: &Evidence, rows: &[Row], total: usize) -> String {
    let from = match source {
        Source::Recorded => format!("the cutoff this store's earlier runs recorded in {FILE}"),
        Source::Given => "--before".to_string(),
        Source::Now => "now".to_string(),
    };
    let t = split.before.map_or_else(|| "none".to_string(), |b| b.to_string());
    let theta = e.pooled.rate().map_or_else(|| "no verdicts".to_string(), |r| format!("θ̄ = {r:.3}"));
    let skip = split.skip;
    let copied = if skip > 0 { format!(", the first {skip} log lines left out as copied") } else { String::new() };
    let mut s = format!(
        "{}: T = {t} ({from}){copied}: verdicts before T: {theta} (arisen {}, not arisen {}); training window [{}, {}) ({TRAIN_DAYS} days)\n",
        lessons.display(),
        e.pooled.arisen,
        e.pooled.not_arisen,
        w.from_ms,
        w.to_ms
    );
    let count = |state: State| rows.iter().filter(|r| r.state == state).count();
    s.push_str(&format!(
        "flagged (P(θ < θ̄) ≥ {FLAG_LEVEL}): {} of {total} lessons: {} settled for their wording, {} no evidence, {} to ask\n",
        rows.len(),
        count(State::Settled),
        count(State::NoEvidence),
        count(State::Ask)
    ));
    for r in rows {
        let mark = match r.state {
            State::Settled => "  (settled)",
            State::NoEvidence => "  (no evidence)",
            State::Ask => "",
        };
        s.push_str(&format!("  {}  a {} n {}  P {:.4}{mark}\n", r.flag.id, r.flag.tally.arisen, r.flag.tally.not_arisen, r.flag.p));
    }
    s
}

/// The channel's name.
fn channel_name(c: crate::wording_replay::Channel) -> String {
    serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// Stage 1's line: each channel's identity-replay fidelity in the training window, judged or reported
/// only; why nothing is asked when no channel is judged.
fn judged_line(scored: Option<&Scored>) -> String {
    let Some(s) = scored else { return "replay: not run (no flagged lesson left to ask)\n".to_string() };
    let row = |c: &crate::wording_replay::ChannelRow| format!("{} {:.3} ({}/{})", channel_name(c.channel), c.fidelity, c.reached_a, c.labelled);
    let (judged, not): (Vec<_>, Vec<_>) = s.channels.iter().partition(|c| s.judged.contains(&c.channel));
    let shown = |rows: &[&crate::wording_replay::ChannelRow]| {
        if rows.is_empty() { "none".to_string() } else { rows.iter().map(|c| row(c)).collect::<Vec<_>>().join(", ") }
    };
    let bar = crate::wording_replay::FIDELITY;
    let mut out = format!("judged channels (identity-replay fidelity ≥ {bar:.2} in the window): {}; reported only: {}\n", shown(&judged), shown(&not));
    if s.judged.is_empty() {
        out.push_str(&format!("nothing is asked: no channel reaches fidelity {bar:.2} in the training window, so no delivery there is evidence\n"));
    }
    out
}

/// The dry run's cost line: the calls, their prompts' size, and their cost at the measured mean.
fn estimate(jobs: &[Job], variants: &str) -> String {
    let chars: usize = jobs.iter().map(|j| j.prompt.chars().count()).sum();
    let cost = match mean_cost(variants) {
        Some(usd) => format!("about ${:.2} (${usd:.4} per call, measured)", jobs.len() as f64 * usd),
        None => "cost not measured yet (the first --apply measures it)".to_string(),
    };
    format!(
        "asking them is {} model calls, prompts of {chars} characters in all, {cost}; scoring and choosing cost 0 tokens; {}. Dry run: nothing written; --apply to ask.",
        jobs.len(),
        void_line(tried(variants))
    )
}

/// The void rule's number so far (`Tried::void_share` against `VOID_STOP`), `kept` and the unusable
/// answers apart.
fn void_line(t: Tried) -> String {
    let share = t.void_share().map_or_else(|| "no answer yet".to_string(), |s| format!("{:.0}%", s * 100.0));
    format!(
        "void so far: {} of {} answered ({share}; the track stops above {:.0}%: {} not narrowed, {} paraphrase); {} kept apart; {} unusable apart (planned again)",
        t.void(),
        t.answered(),
        VOID_STOP * 100.0,
        t.not_narrowed,
        t.paraphrase,
        t.kept,
        t.unusable
    )
}

/// `--apply`'s summary lines, each count `Report`'s: `written` (chosen) of `asked` (a model call made,
/// answered or not); `kept`; the voids; `erased` (not asked: erased, gone or reworded before the call);
/// `dropped`; `raced`; `failed` (nothing written for an error, a lesson never asked once the run gave up
/// among them; printed only when there is one, each on stderr, `applied`); `cost_usd` (every answer's);
/// the probe's `probe_wins` of `probe_of` (the lessons whose chosen or kept line this run wrote).
fn summary(r: &Report) -> String {
    let by: Vec<String> = Direction::ALL.iter().map(|d| format!("{} {}", d.name(), r.chosen.get(d).copied().unwrap_or(0))).collect();
    let failed = if r.failed.is_empty() { String::new() } else { format!("; {} failed (nothing written; see stderr)", r.failed.len()) };
    format!(
        "chosen for {} of {} asked lessons ({}); kept the stored wording for {} (no candidate won); void: {} not narrowed, {} paraphrase, {} unusable; \
         {} erased, gone or reworded before the call (not asked); {} dropped (an erase since its prompt was read changed it; nothing written); \
         {} raced (another run settled the wording or recorded another cutoff first; nothing written){failed}; ${:.4} for the answers\n\
         level probe (never delivered early; reported, never chosen): it cuts never without losing up for {} of {} lessons with a scored line written",
        r.written(),
        r.asked,
        by.join(", "),
        r.kept,
        r.not_narrowed,
        r.paraphrase,
        r.unusable,
        r.erased,
        r.dropped,
        r.raced,
        r.cost_usd,
        r.probe_wins,
        r.probe_of
    )
}

/// `--apply`'s summary, each failure on stderr, and the exit code: 1 when a rewording failed.
fn applied(r: &Report) -> i32 {
    println!("{}", summary(r));
    for (id, e) in &r.failed {
        eprintln!("borg memory reword: {id}: {e}: nothing written; {}", e.advice());
    }
    i32::from(!r.failed.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("borg-variants-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn verdict(kind: &str, lessons: &[&str], ms: i64, channel: &str, reasons: &[&str]) -> String {
        json!({"kind": kind, "session": "s", "lessons": lessons, "ms": ms, "repo": "r", "channel": channel, "reasons": reasons}).to_string()
    }

    fn challenge(id: &str, question: &str) -> Challenge {
        Challenge { id: id.into(), version: 2, question: question.into(), consequence: "the budget leaks".into(), ..Challenge::default() }
    }

    fn line(id: &str, base: &str, question: &str, ms: i64, void: Option<Void>) -> String {
        let w = Written { id, base, question, consequence: "c", why: "w", ms, model: "claude:m", usd: 0.03, before: Some(5), void, ..Written::default() };
        serde_json::to_string(&w).unwrap()
    }

    fn job<'a>(c: &'a Challenge, prompt: &str) -> Job<'a> {
        Job { lesson: c, base: c.ver(), prompt: prompt.into(), matched: Vec::new() }
    }

    fn reach(n: usize, a: usize, b: usize) -> crate::wording_replay::Reach {
        crate::wording_replay::Reach { n, a, b, lost: a.saturating_sub(b), gained: b.saturating_sub(a) }
    }

    /// A score: up (n, a, b), never (n, a, b), the unlabelled reaches added.
    fn score(up: (usize, usize, usize), never: (usize, usize, usize), extra_b: usize) -> Score {
        Score { up: reach(up.0, up.1, up.2), never: reach(never.0, never.1, never.2), extra_b, lost_b: 0 }
    }

    /// Three candidates, one per direction, each its own question.
    fn three() -> Value {
        let c = |d: &str, q: &str| json!({"direction": d, "question": q, "facets": [format!("{d} facet")], "consequence": "", "why": format!("{d} why")});
        json!({"candidates": [
            c("narrow", "Before resetting a token budget in a retry loop, has draining the place been considered?"),
            c("broaden", "Before any resource counter is reset, has its consumer been drained?"),
            c("re-term", "Is the token place drained by a consumer transition before the reset?"),
        ]})
    }

    /// The open variant is the latest of the lesson's current wording; a stale base (a merge since) and a
    /// void are no variant; a missing file is empty; a line that does not parse is skipped.
    #[test]
    fn the_loader_keeps_the_latest_variant_of_the_current_wording() {
        let text = [
            line("L1", "L1@v1#aa", "old wording's?", 1, None),
            line("L1", "L1@v2#bb", "first?", 2, None),
            line("L1", "L1@v2#bb", "second?", 3, None),
            line("L2", "L2@v1#cc", "", 4, Some(Void::Paraphrase)),
            line("L3", "L3@v1#dd", "stale?", 5, None),
            line("L2", "L2@v1#cc", "", 6, Some(Void::Kept)),
            "{torn".into(),
            json!({"id": "L4", "base": "L4@v1#ee", "ms": 6}).to_string(),
        ]
        .join("\n");
        let current = |id: &str| match id {
            "L1" => Some("L1@v2#bb".to_string()),
            "L2" => Some("L2@v1#cc".to_string()),
            "L3" => Some("L3@v2#ff".to_string()),
            "L4" => Some("L4@v1#ee".to_string()),
            _ => None,
        };
        let open = open(&text, current);
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(open["L1"].question, "second?");
        assert!(matches!(open["L1"].question, Cow::Borrowed(_)), "borrowed from the file");
        assert_eq!(tried(&text), Tried { variants: 4, kept: 1, not_narrowed: 0, paraphrase: 1, unusable: 0 }, "a line without question or void is no line");
        assert!((mean_cost(&text).unwrap() - 0.03).abs() < 1e-12);
        let d = temp("missing");
        assert_eq!(read(&d.join("lessons.jsonl")), "");
        assert!(open_of(&read(&d.join("lessons.jsonl"))).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    fn open_of(text: &str) -> Rewrites<'_> {
        open(text, |_| Some(String::new()))
    }

    /// A run on the store of `lessons`, its erases as they are now.
    fn batch(lessons: &Path) -> Batch<'_> {
        Batch {
            lessons,
            split: Split { skip: 3, before: Some(40) },
            window: window(Some(40), 9),
            room: usize::MAX,
            now: 9,
            model: "claude:m",
            erased: Erased::current_beside(lessons),
            judged: vec![Channel::Live],
        }
    }

    /// A void is written with its reason and no text, and reads back as one.
    #[test]
    fn a_void_line_holds_no_text() {
        let c = challenge("L1", "Is the budget drained?");
        let job = job(&c, "");
        let s = serde_json::to_string(&written(&job, Settled::Void(Void::NotNarrowed), &batch(Path::new("/s/lessons.jsonl")), 0.01)).unwrap();
        assert!(!s.contains("question") && !s.contains("why") && !s.contains("candidates") && s.contains(r#""void":"not_narrowed""#), "{s}");
        let back: Vec<Line> = lines(&s).collect();
        assert_eq!((back.len(), back[0].void), (1, Some(Void::NotNarrowed)));
        assert_eq!((back[0].before, back[0].copied), (Some(40), true), "the run's cutoff and its copied prefix on the line");
    }

    /// A chosen candidate's line holds its wording on top, every candidate with its score, A's score and
    /// the probe's, and reads back as written; `kept` holds the candidates without a wording on top, is
    /// no open variant, and is counted apart from the void share.
    #[test]
    fn a_scored_line_round_trips_with_its_candidates() {
        let c = challenge("L1", "Is the budget drained?");
        let job = job(&c, "");
        let Reworded::Candidates(proposals) = decide(&c.question, &c.consequence, three()) else { panic!("three candidates") };
        let scores = LessonScores {
            base: c.ver(),
            a: score((3, 3, 3), (5, 5, 5), 0),
            candidates: vec![score((3, 3, 2), (5, 5, 0), 0), score((3, 3, 3), (5, 5, 1), 4), score((3, 3, 3), (5, 5, 5), 0)],
            no_early: score((3, 3, 3), (5, 5, 2), 0),
            matched: vec!["budget".into()],
            ..LessonScores::default()
        };
        let b = batch(Path::new("/s/lessons.jsonl"));
        let chosen = choose(&scores);
        assert_eq!(chosen, Some(1), "the first loses an up delivery, the third cuts nothing");
        let s = serde_json::to_string(&written(&job, Settled::Scored { proposals: &proposals, scores: &scores, chosen }, &b, 0.02)).unwrap();
        let back: Vec<Line> = lines(&s).collect();
        assert_eq!(back.len(), 1, "{s}");
        let l = &back[0];
        assert_eq!((l.void, l.direction, l.chosen), (None, Some(Direction::Broaden), Some(1)), "{s}");
        assert_eq!(l.question, proposals[1].candidate.question);
        assert_eq!(l.consequence, "the budget leaks", "the old consequence when none is given");
        assert_eq!(l.swapped_facets(), Some(vec!["broaden facet".to_string()]));
        assert_eq!(l.candidates.len(), 3);
        let dirs: Vec<Direction> = l.candidates.iter().map(|p| p.direction).collect();
        assert_eq!(dirs, Direction::ALL);
        assert_eq!(l.candidates[2].question, proposals[2].candidate.question);
        assert_eq!(l.candidates[0].score.up, Counts { n: 3, a: 3, b: 2, lost: 1, gained: 0 });
        assert_eq!((l.candidates[1].score.extra_b, l.candidates[1].why.as_ref()), (4, "broaden why"));
        assert_eq!(
            (l.a.map(|a| a.never), l.no_early.map(|p| p.never)),
            (Some(Counts { n: 5, a: 5, b: 5, lost: 0, gained: 0 }), Some(Counts { n: 5, a: 5, b: 2, lost: 3, gained: 0 }))
        );
        assert!(s.contains(r#""direction":"broaden""#) && s.contains(r#""direction":"re-term""#), "{s}");
        assert_eq!(open(&s, |_| Some(c.ver())).len(), 1);

        let kept = LessonScores { candidates: vec![score((3, 3, 3), (5, 5, 5), 0); 3], ..scores.clone() };
        let k = serde_json::to_string(&written(&job, Settled::Scored { proposals: &proposals, scores: &kept, chosen: choose(&kept) }, &b, 0.02)).unwrap();
        let back: Vec<Line> = lines(&k).collect();
        assert_eq!((back[0].void, back[0].chosen, back[0].question.as_ref(), back[0].candidates.len()), (Some(Void::Kept), None, "", 3), "{k}");
        assert_eq!(back[0].swapped_facets(), None);
        assert!(open(&k, |_| Some(c.ver())).is_empty(), "kept is no variant");
        let both = format!("{s}\n{k}");
        let t = tried(&both);
        assert_eq!((t.variants, t.kept, t.answered(), t.void_share()), (1, 1, 2, Some(0.0)));
        // A line of attempt 1 swaps no facets.
        let one = line("L1", &c.ver(), "q?", 1, None);
        assert_eq!(lines(&one).next().unwrap().swapped_facets(), None);
    }

    /// The choice rule's branches: no winner when every candidate loses an up delivery or cuts no never
    /// one; among winners the most never cut, then the fewest added unlabelled reaches, then the first.
    #[test]
    fn the_choice_keeps_up_and_cuts_never() {
        let of = |candidates: Vec<Score>| LessonScores { candidates, ..LessonScores::default() };
        assert_eq!(choose(&of(vec![])), None, "no candidate");
        assert_eq!(choose(&of(vec![score((4, 4, 3), (9, 9, 0), 0)])), None, "loses an up delivery, however much it cuts");
        assert_eq!(choose(&of(vec![score((4, 4, 4), (9, 9, 9), 0)])), None, "cuts no never delivery");
        assert_eq!(choose(&of(vec![score((4, 4, 4), (9, 9, 10), 0)])), None, "reaches more never deliveries");
        assert_eq!(choose(&of(vec![score((4, 2, 3), (9, 9, 8), 0)])), Some(0), "reaches more up deliveries than A and cuts one");
        assert_eq!(choose(&of(vec![score((4, 4, 4), (9, 9, 8), 0), score((4, 4, 4), (9, 9, 5), 7)])), Some(1), "the most never cut");
        assert_eq!(choose(&of(vec![score((4, 4, 4), (9, 9, 5), 3), score((4, 4, 4), (9, 9, 5), 1)])), Some(1), "then the fewest extra reaches");
        assert_eq!(choose(&of(vec![score((4, 4, 4), (9, 9, 5), 1), score((4, 4, 4), (9, 9, 5), 1)])), Some(0), "then the first");
        assert_eq!(choose(&of(vec![score((4, 4, 3), (9, 9, 0), 0), score((4, 4, 4), (9, 9, 8), 9)])), Some(1), "the loser is passed over");
        assert!(!wins(&score((0, 0, 0), (0, 0, 0), 0)), "no evidence wins nothing");
        let mut swap = score((2, 1, 1), (3, 3, 1), 0);
        swap.up.lost = 1;
        swap.up.gained = 1;
        assert!(!wins(&swap), "an up delivery lost is lost, whatever B gains elsewhere");
    }

    /// Stage 2 stands on stage 1's channels whatever their order; another set, a subset or none is
    /// another evidence.
    #[test]
    fn the_same_channels_in_any_order_are_the_same() {
        use Channel::{Early, Live, Stop};
        assert!(same_channels(&[Live, Early], &[Early, Live]));
        assert!(same_channels(&[Live, Early, Live], &[Early, Live]), "a set");
        assert!(!same_channels(&[Live, Early], &[Live, Stop]));
        assert!(!same_channels(&[Live, Early], &[Live]));
        assert!(!same_channels(&[], &[Live]));
    }

    /// A line of attempt 1 (no `before`, no `chosen`) settles no wording for attempt 2: the lesson is
    /// planned to ask, an answer for it fits, and the line is no answer of the void share; the same line
    /// with a cutoff (attempt 2's) settles it.
    #[test]
    fn a_line_of_attempt_one_settles_nothing_for_attempt_two() {
        let c = challenge("L1", "Is the budget drained?");
        let all = [c.clone()];
        let flags = || vec![Flag { id: "L1", tally: Tally::default(), p: 1.0 }];
        let old = |void: Option<&str>| {
            // As attempt 1 wrote them: with its own cutoff, and no `attempt`.
            let mut l = json!({"id": "L1", "base": c.ver(), "question": "Before a retry, is the budget drained?", "consequence": "c", "why": "w", "ms": 1, "model": "m", "usd": 0.02, "before": 900, "copied": false});
            if let Some(v) = void {
                l = json!({"id": "L1", "base": c.ver(), "ms": 1, "model": "m", "usd": 0.02, "void": v, "before": 900, "copied": false});
            }
            l.to_string()
        };
        let attempt_one = [old(None), old(Some("kept")), old(Some("not_narrowed")), old(Some("paraphrase"))].join("\n");
        assert_eq!(lines(&attempt_one).count(), 4);
        assert_eq!(plan(&all, flags(), &attempt_one)[0].state, State::Ask, "asked under attempt 2");
        assert!(fits(&attempt_one, &job(&c, "p"), &Split { skip: 0, before: Some(500) }), "an answer joins it");
        assert_eq!(tried(&attempt_one), Tried::default(), "no answer of attempt 2's void share");
        assert_eq!(recorded(&attempt_one), Ok(None), "attempt 1's cutoff is not attempt 2's");
        assert!(open(&attempt_one, |_| Some(c.ver())).is_empty(), "no open variant of attempt 2");
        let two = line("L1", &c.ver(), "", 1, Some(Void::NotNarrowed));
        assert_eq!(plan(&all, flags(), &format!("{attempt_one}\n{two}"))[0].state, State::Settled);
        assert!(!fits(&two, &job(&c, "p"), &Split { skip: 0, before: Some(5) }));
        assert_eq!(tried(&format!("{attempt_one}\n{two}")), Tried { not_narrowed: 1, ..Tried::default() });
    }

    /// P(θ < θ̄) under Beta(1 + a, 1 + n) at θ̄ = 0.5: Beta(2, 7) is I = 247/256 = 0.9648 (flagged),
    /// Beta(2, 6) is 120/128 = 0.9375 (not).
    #[test]
    fn the_flag_rule_is_the_beta_tail_at_the_pooled_rate() {
        assert!((p_below(Tally { arisen: 1, not_arisen: 6 }, 0.5) - 247.0 / 256.0).abs() < 1e-9);
        assert!((p_below(Tally { arisen: 1, not_arisen: 5 }, 0.5) - 120.0 / 128.0).abs() < 1e-9);
        // A store pooled at exactly 0.5: Lb (1 of 7) is flagged, Lc (1 of 6) and La are not.
        let mut log = Vec::new();
        log.push(verdict(outcome::CHANGED, &["Lb"], 1, "stop", &["it came up"]));
        log.extend((0..6).map(|i| verdict(outcome::NOT_ARISEN, &["Lb"], 2 + i, "stop", &[""])));
        log.push(verdict(outcome::IGNORED, &["Lc"], 10, "early", &[""]));
        log.extend((0..5).map(|i| verdict(outcome::NOT_ARISEN, &["Lc"], 11 + i, "stop", &[""])));
        log.extend((0..9).map(|i| verdict(outcome::REMAINS, &["La"], 20 + i, "stop", &[""])));
        log.push(verdict(outcome::NOT_ARISEN, &["La"], 30, "stop", &[""]));
        let text = log.join("\n");
        let e = verdicts(&text, None, 0);
        assert_eq!(e.pooled, Tally { arisen: 11, not_arisen: 12 });
        // Not quite 0.5: add one arisen of a third lesson.
        let text = format!("{text}\n{}", verdict(outcome::CHANGED, &["Ld"], 31, "stop", &[""]));
        let e = verdicts(&text, None, 0);
        assert_eq!(e.pooled.rate(), Some(0.5));
        let ids: Vec<&str> = flagged(&e).iter().map(|f| f.id).collect();
        assert_eq!(ids, ["Lb"]);
        assert_eq!(e.lessons["Lb"].reasons, [Reason { ms: 1, arisen: true, text: "it came up".into() }], "empty reasons are kept out");
    }

    /// The cutoff counts only verdicts before it (θ̄ too); placebo-channel records and unclear verdicts
    /// never count; the copied prefix is left out.
    #[test]
    fn the_cutoff_placebos_and_copies_are_respected() {
        let mut log: Vec<String> = (0..8).map(|i| verdict(outcome::NOT_ARISEN, &["L1"], i, "stop", &["no"])).collect();
        log.push(verdict(outcome::CHANGED, &["L1"], 100, "stop", &["yes"]));
        log.extend((0..20).map(|i| verdict(outcome::CHANGED, &["L1"], 200 + i, outcome::PLACEBO, &["placebo"])));
        log.push(verdict(outcome::UNCLEAR, &["L1"], 300, "stop", &["?"]));
        log.push(json!({"kind": "graded", "session": "s", "lessons": ["L1"], "ms": 301, "repo": "r"}).to_string());
        let text = log.join("\n");
        let all = verdicts(&text, None, 0);
        assert_eq!(all.lessons["L1"].tally, Tally { arisen: 1, not_arisen: 8 }, "placebos and unclear verdicts never count");
        assert_eq!(all.times.len(), 9);
        let before = verdicts(&text, Some(100), 0);
        assert_eq!((before.lessons["L1"].tally, before.pooled), (Tally { arisen: 0, not_arisen: 8 }, Tally { arisen: 0, not_arisen: 8 }));
        assert_eq!(before.times.len(), 9, "the split reads every record");
        assert_eq!(split_ms(&before.times), Some(6), "70% of 9 records: the 7th in time");
        // The first three lines are another store's: left out.
        let other = log[..3].join("\n") + "\n" + &verdict(outcome::CHANGED, &["L9"], 5, "stop", &[]);
        let skip = copied_prefix(&text, &other);
        assert_eq!(skip, 3);
        assert_eq!(verdicts(&text, None, skip).lessons["L1"].tally.not_arisen, 5);
        assert_eq!(copied_prefix(&text, ""), 0);
    }

    /// Content words decide: the same ones in another order (function words aside) are a paraphrase, one
    /// more of seven is not (6/7 < 0.9), 9 of 10 shared is (the bar is inclusive); the regret form's own
    /// words are no content.
    #[test]
    fn a_paraphrase_shares_its_content_words() {
        let old = "Does the net drain the budget place with an explicit consumer?";
        assert!(paraphrase(old, old));
        assert!(paraphrase(old, "With an explicit consumer, does the net drain the budget place?"));
        assert!(paraphrase(old, "Has the net's explicit consumer been considered: does it drain the budget place?"), "the house form's words are no content");
        assert!(!paraphrase(old, "Does the net drain the budget place with an explicit consumer, always?"), "6 of 7");
        let ten = "alpha bravo charlie delta echo foxtrot golf hotel india juliet";
        assert!(paraphrase(ten, "alpha bravo charlie delta echo foxtrot golf hotel india"), "9 of 10");
        assert!(
            content_words("Before X in Y, has the risk been considered?").iter().all(|w| w == "risk"),
            "{:?}",
            content_words("Before X in Y, has the risk been considered?")
        );
        let narrowed = "Before resetting a token budget in a Petri net retry loop, has draining the budget place with an explicit consumer been considered?";
        assert!(!paraphrase(old, narrowed));
        let one = |d: &str, q: &str, c: &str, facets: Value| json!({"direction": d, "question": q, "facets": facets, "consequence": c, "why": "only  retries"});
        let answer = |cs: Vec<Value>| json!({ "candidates": cs });
        assert_eq!(decide(old, "c", answer(vec![one("narrow", old, "", json!([]))])), Reworded::Void(Void::Paraphrase), "every candidate a paraphrase");
        assert_eq!(decide(old, "c", answer(vec![])), Reworded::Void(Void::NotNarrowed), "no candidate proposed");
        let got = decide(
            old,
            " the  budget leaks ",
            answer(vec![
                one("narrow", narrowed, " ", json!([" token  budget ", " ", "retry loop"])),
                one("narrow", "Before any deploy, has the budget been drained elsewhere?", "", json!([])),
                one("broaden", old, "", json!([])),
                one("re-term", "  ", "", json!([])),
            ]),
        );
        let want = Proposal {
            direction: Direction::Narrow,
            candidate: Candidate {
                question: narrowed.into(),
                facets: vec!["token budget".into(), "retry loop".into()],
                consequence: "the budget leaks".into(),
            },
            why: "only retries".into(),
        };
        assert_eq!(got, Reworded::Candidates(vec![want]), "the second narrow, the paraphrase and the empty question are dropped");
        // No rewording at all is a void of its own: no answer, planned again.
        assert_eq!(decide(old, "c", answer(vec![one("narrow", "  ", "", json!([]))])), Reworded::Void(Void::Unusable));
        assert_eq!(decide(old, "c", json!({"narrowed": true, "question": narrowed})), Reworded::Void(Void::Unusable), "attempt 1's schema");
        assert_eq!(decide(old, "c", answer(vec![one("sideways", narrowed, "", json!([]))])), Reworded::Void(Void::Unusable), "no direction of the schema");
    }

    /// The reasons fit the budget the came-up ones first, then the never-came-up ones newest first, the
    /// oldest of each kind dropped; the prompt holds both kinds under their headings, the lesson and its
    /// incident, and never its id.
    #[test]
    fn the_prompt_is_sized_by_the_budget_came_up_first_oldest_dropped() {
        let r = |ms: i64, arisen: bool, text: &str| Reason { ms, arisen, text: Cow::Owned(text.into()) };
        let reasons = vec![r(1, false, "oldest never"), r(2, true, "came up once"), r(3, false, "newest never")];
        assert_eq!(fit(usize::MAX, &reasons).len(), 3);
        let two = "came up once".len() + "newest never".len() + 6;
        let kept: Vec<i64> = fit(two, &reasons).iter().map(|r| r.ms).collect();
        assert_eq!(kept, [2, 3], "in time order, the oldest dropped");
        let one: Vec<i64> = fit(two - 1, &reasons).iter().map(|r| r.ms).collect();
        assert_eq!(one, [2], "room for one: the older came-up reason, not the newer never-came-up one");
        assert!(fit(0, &reasons).is_empty());
        let c = Challenge {
            situations: vec!["on a retry".into()],
            facets: vec!["token budget".into()],
            area: "correctness".into(),
            ..challenge("Lsecret-id", "Is the budget drained?")
        };
        let matched = ["budget".to_string(), "drained".to_string()];
        let full = prompt(&c, "agent's proposal: reset it", &matched, &reasons, usize::MAX);
        assert!(
            full.contains(
                "question: Is the budget drained?\nfacets:\n- token budget\nsituations:\n- on a retry\nconsequence: the budget leaks\narea: correctness"
            ),
            "{full}"
        );
        assert!(full.contains("agent's proposal: reset it") && !full.contains("Lsecret-id"));
        assert!(full.contains("(every candidate must keep them)\nbudget, drained\n"), "{full}");
        assert!(full.contains("(every candidate must keep matching)\n- came up once\n"), "{full}");
        assert!(full.contains("(every candidate must stop matching)\n- oldest never\n- newest never\n"), "{full}");
        let bare = prompt(&c, "x", &matched, &[], usize::MAX);
        // The fixed part reserves the longer empty-section line twice.
        let room = bare.chars().count() + 2 * (LEFT_OUT.len() - NONE.len()) + "newest never".len() + 3;
        let small = prompt(&c, "x", &matched, &reasons, room);
        assert!(small.contains("- came up once") && !small.contains("oldest never") && !small.contains("newest never"), "{small}");
        assert!(small.contains(&format!("(every candidate must stop matching)\n{LEFT_OUT}")), "reasons left out are not \"none recorded\": {small}");
        assert!(small.chars().count() <= room, "within the budget");
    }

    /// When the lesson and its incident alone fill the budget, each section says its reasons were left
    /// out for room, not that none were recorded; a kind without reasons still says none were.
    #[test]
    fn reasons_left_out_for_room_are_not_none_recorded() {
        let c = challenge("L1", "Is the budget drained?");
        let reasons = [Reason { ms: 1, arisen: false, text: "only docs were edited".into() }];
        let tight = prompt(&c, &"incident ".repeat(50), &[], &reasons, 10);
        assert!(tight.contains(&format!("(every candidate must keep them)\n{NONE}")), "{tight}");
        assert!(tight.contains("facets:\n(none)\n"), "{tight}");
        assert!(tight.contains(&format!("(every candidate must keep matching)\n{NONE}")), "{tight}");
        assert!(tight.contains(&format!("(every candidate must stop matching)\n{LEFT_OUT}")), "{tight}");
        assert!(!tight.contains("only docs were edited"), "{tight}");
    }

    /// A tight budget keeps every came-up reason that fits before any never-came-up one, however much
    /// newer the latter are; the room left is filled with the newest never-came-up ones.
    #[test]
    fn a_tight_budget_keeps_the_came_up_reasons_first() {
        let r = |ms: i64, arisen: bool, text: &str| Reason { ms, arisen, text: Cow::Owned(text.into()) };
        let mut reasons: Vec<Reason> = (0..6).map(|i| r(100 + i, false, "never 0123")).collect();
        reasons.push(r(1, true, "up 0123456"));
        reasons.push(r(2, true, "up 6543210"));
        let line = "never 0123".len() + 3;
        let kept: Vec<(i64, bool)> = fit(3 * line, &reasons).iter().map(|r| (r.ms, r.arisen)).collect();
        assert_eq!(kept, [(1, true), (2, true), (105, false)], "both came-up reasons, then the newest never-came-up one");
        let kept: Vec<i64> = fit(line, &reasons).iter().map(|r| r.ms).collect();
        assert_eq!(kept, [2], "the newest came-up reason alone");
    }

    #[test]
    fn arguments_parse_and_refuse() {
        let a = parse(&["--apply", "--before", "123", "--store", "/s", "--jobs", "2", "--copied-from", "/o"]).unwrap();
        assert_eq!(a, Args { apply: true, store: Some("/s"), dir: None, copied_from: Some("/o"), before: Some(123), jobs: Some(2) });
        assert_eq!(parse(&["--before"]), Err(ArgsError::Missing("--before".into())));
        assert_eq!(parse(&["--before", "soon"]), Err(ArgsError::Number("--before".into(), "soon".into())));
        assert_eq!(parse(&["L1"]), Err(ArgsError::Unknown("L1".into())));
    }

    type Calls = Mutex<Vec<HashMap<String, Probed>>>;

    /// A replay that judges the live channel (none without `judged`) and gives each lesson asked for
    /// three up deliveries A reaches if it is among `evidence` (else none), five never ones, and per
    /// candidate by index: one that loses an up delivery, one that cuts three never ones, one that cuts
    /// none; the probe cuts four. Each call's lessons and candidates are recorded in `calls`.
    fn replay<'c>(
        calls: &'c Calls,
        evidence: &'c [&'c str],
        judged: bool,
    ) -> impl Fn(&Path, Window, &HashMap<String, Probed>) -> Result<Scored, ReplayError> + 'c {
        move |_, _, asked| {
            calls.lock().unwrap().push(asked.clone());
            let lessons = asked
                .iter()
                .map(|(id, p)| {
                    let cs = &p.candidates;
                    let up = if evidence.contains(&id.as_str()) { 3 } else { 0 };
                    let by = [score((up, up, up.saturating_sub(1)), (5, 5, 0), 0), score((up, up, up), (5, 5, 2), 1), score((up, up, up), (5, 5, 5), 0)];
                    let candidates = (0..cs.len()).map(|i| by[i % 3]).collect();
                    let a = score((up, up, up), (5, 5, 5), 0);
                    (
                        id.clone(),
                        LessonScores {
                            base: p.base.clone(),
                            a,
                            candidates,
                            no_early: score((up, up, up), (5, 5, 1), 0),
                            matched: vec!["budget".into()],
                            ..LessonScores::default()
                        },
                    )
                })
                .collect();
            let judged = if judged { vec![crate::wording_replay::Channel::Live] } else { Vec::new() };
            Ok(Scored { judged, lessons, ..Scored::default() })
        }
    }

    /// `fill` asks every lesson, scores the answers' candidates in one replay and writes one line per
    /// answer: the winner (the second candidate) with its scores; a lesson erased while the model
    /// answers gets none, and the erase, which left the other's prompt as it was sent, keeps its answer.
    /// The replay, run after the erase, finds no delivery of the erased lesson (`a` all zero, as the real
    /// replay gives it): that is a dropped answer, not a failure (no evidence) of a lesson that is gone.
    #[test]
    fn fill_writes_a_line_per_answer_and_none_for_an_erased_lesson() {
        let d = temp("fill");
        let lessons = d.join("lessons.jsonl");
        let lesson = |id: &str, q: &str| json!({"id": id, "origin_ms": 1, "version": 1, "question": q, "consequence": "the budget leaks"}).to_string();
        std::fs::write(&lessons, [lesson("A", "Is the budget drained?"), lesson("B", "Is the cache flushed?")].join("\n") + "\n").unwrap();
        let all = current(&lessons);
        let a = &all[0];
        let e = Evidence::default();
        let jobs: Vec<Job> = all.iter().map(|c| Job { prompt: prompt_of(c, &e, &HashMap::new(), &[], usize::MAX), ..job(c, "") }).collect();
        let ask = |p: &str, _: &Value| {
            if p.contains("cache flushed") {
                let rec =
                    crate::forget::Record { kind: crate::forget::KIND, ms: 1, by: "ann@example.com".into(), lessons: vec!["B".into()], ..Default::default() };
                learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
            }
            Some((three(), Some(0.02)))
        };
        let calls = Calls::default();
        let fake = replay(&calls, &["A", "B"], true);
        let after_the_erase = |h: &Path, w: Window, asked: &HashMap<String, Probed>| -> Result<Scored, ReplayError> {
            let mut s = fake(h, w, asked)?;
            if let Some(b) = s.lessons.get_mut("B") {
                b.a = Score::default();
            }
            Ok(s)
        };
        let r = fill(&batch(&lessons), &jobs, &ask, &after_the_erase, 1);
        assert_eq!((r.written(), r.chosen.get(&Direction::Broaden), r.dropped, r.erased, r.failed.len()), (1, Some(&1), 1, 0, 0), "{r:?}");
        assert!(summary(&r).starts_with("chosen for 1 of 2 asked lessons") && !summary(&r).contains("failed"), "{}", summary(&r));
        assert_eq!((r.probe_wins, r.probe_of), (1, 1), "the probe counts the lessons whose line was written: A, not the dropped B");
        drop(fake);
        let calls = calls.into_inner().unwrap();
        assert_eq!(calls.len(), 1, "one replay for every answer");
        assert_eq!((calls[0]["A"].candidates.len(), calls[0]["B"].candidates.len()), (3, 3));
        assert_eq!(calls[0]["A"].candidates[0].facets, ["narrow facet"], "the whole group is scored");
        assert!((r.cost_usd - 0.04).abs() < 1e-12);
        let text = read(&lessons);
        let all: Vec<Line> = lines(&text).collect();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].id.as_ref(), all[0].base.as_ref(), all[0].ms, all[0].model.as_ref()), ("A", a.ver().as_str(), 9, "claude:m"));
        assert_eq!(all[0].consequence, "the budget leaks", "the old consequence when none is given");
        assert_eq!((all[0].chosen, all[0].candidates.len(), all[0].before), (Some(1), 3, Some(40)));
        let _ = std::fs::remove_dir_all(d);
    }

    /// The summary's numbers are the run's: a run whose lessons give a chosen candidate (A), `kept` (K),
    /// a failure (F: the replay reaches none of its "came up" deliveries), a drop (D: erased while the
    /// model answers) and an erase before the call (E, in the same erase): five lessons, four asked.
    #[test]
    fn the_summary_counts_what_the_run_did() {
        let d = temp("summary");
        let lessons = d.join("lessons.jsonl");
        let ids = ["A", "K", "F", "D", "E"];
        let text: String = ids
            .iter()
            .map(|id| {
                json!({"id": id, "origin_ms": 1, "version": 1, "question": format!("Is the {id} budget drained?"), "consequence": "c"}).to_string() + "\n"
            })
            .collect();
        std::fs::write(&lessons, text).unwrap();
        let all = current(&lessons);
        let e = Evidence::default();
        let jobs: Vec<Job> = all.iter().map(|c| Job { prompt: prompt_of(c, &e, &HashMap::new(), &[], usize::MAX), ..job(c, "") }).collect();
        let ask = |p: &str, _: &Value| {
            if p.contains("Is the D budget") {
                let rec = crate::forget::Record {
                    kind: crate::forget::KIND,
                    ms: 1,
                    by: "ann@example.com".into(),
                    lessons: vec!["D".into(), "E".into()],
                    ..Default::default()
                };
                learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
            }
            // K's one candidate loses an up delivery (the fake replay's first): no winner, kept.
            let answer = if p.contains("Is the K budget") { json!({"candidates": [three()["candidates"][0].clone()]}) } else { three() };
            Some((answer, Some(0.01)))
        };
        let calls = Calls::default();
        let r = fill(&batch(&lessons), &jobs, &ask, &replay(&calls, &["A", "K", "D"], true), 1);
        assert_eq!((r.asked, r.written(), r.kept, r.erased, r.dropped, r.raced, r.failed.len()), (4, 1, 1, 1, 1, 0, 1), "{r:?}");
        assert!(matches!(&r.failed[..], [(id, RewordError::NoEvidence)] if id == "F"), "{:?}", r.failed);
        assert_eq!(
            summary(&r),
            "chosen for 1 of 4 asked lessons (narrow 0, broaden 1, re-term 0); kept the stored wording for 1 (no candidate won); \
             void: 0 not narrowed, 0 paraphrase, 0 unusable; 1 erased, gone or reworded before the call (not asked); \
             1 dropped (an erase since its prompt was read changed it; nothing written); \
             0 raced (another run settled the wording or recorded another cutoff first; nothing written); 1 failed (nothing written; see stderr); \
             $0.0400 for the answers\n\
             level probe (never delivered early; reported, never chosen): it cuts never without losing up for 2 of 2 lessons with a scored line written"
        );
        let written: Vec<(String, Option<Void>)> = lines(&read(&lessons)).map(|l| (l.id.into_owned(), l.void)).collect();
        assert_eq!(written, [("A".to_string(), None), ("K".to_string(), Some(Void::Kept))]);
        assert_eq!(applied(&r), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    /// Each failure's advice says what the next run does with the lesson: a re-run asks again after a
    /// missing answer, while a refusal of stage 2 leaves it to stage 1, which usually finds no evidence.
    #[test]
    fn each_failure_advises_what_the_next_run_does() {
        assert!(RewordError::NoAnswer.advice().starts_with("re-run once the model answers"));
        assert!(RewordError::GaveUp.to_string().contains(&format!("failed {} times", crate::runner::MAX_FAILURES)));
        assert!(RewordError::NoEvidence.advice().contains("usually finds no evidence then, and does not ask it"));
        assert!(RewordError::Judged.advice().contains("judges the channels afresh"));
        let erasing = RewordError::Fence(crate::fence::FenceError::Erasing { dir: PathBuf::from("/s") });
        assert!(erasing.advice().starts_with("re-run once the erase"));
    }

    /// An erase while the model answers that takes text the prompt held (a reason, by text) drops the
    /// answer after the scoring: the store no longer gives the prompt it was answered from.
    #[test]
    fn an_erase_of_text_the_prompt_held_drops_the_answer() {
        let d = temp("changed");
        let lessons = d.join("lessons.jsonl");
        let lesson = json!({"id": "A", "origin_ms": 1, "version": 1, "question": "Is the budget drained?", "consequence": "c"}).to_string();
        std::fs::write(&lessons, lesson + "\n").unwrap();
        let log = [verdict(outcome::NOT_ARISEN, &["A"], 1, "stop", &["the zebra phrase came by"]), verdict(outcome::NOT_ARISEN, &["A"], 2, "stop", &["docs"])];
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        let b = Batch { split: Split { skip: 0, before: None }, ..batch(&lessons) };
        let all = current(&lessons);
        let text = log.join("\n");
        let e = verdicts(&text, None, 0);
        let jobs = [Job { prompt: prompt_of(&all[0], &e, &HashMap::new(), &[], usize::MAX), ..job(&all[0], "") }];
        assert!(jobs[0].prompt.contains("zebra phrase"));
        let ask = |_: &str, _: &Value| {
            std::fs::write(d.join("outcomes.jsonl"), log[1].clone() + "\n").unwrap();
            let rec = crate::forget::Record { kind: crate::forget::KIND, ms: 1, by: "ann@example.com".into(), lessons: vec!["Z".into()], ..Default::default() };
            learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
            Some((three(), Some(0.01)))
        };
        let calls = Calls::default();
        let r = fill(&b, &jobs, &ask, &replay(&calls, &["A"], true), 1);
        assert_eq!((r.written(), r.dropped, r.erased, r.failed.len()), (0, 1, 0, 0), "{r:?}");
        assert_eq!((r.probe_wins, r.probe_of), (0, 0), "no line written, no probe counted");
        assert!(read(&lessons).is_empty());
        assert!((r.cost_usd - 0.01).abs() < 1e-12);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A replay that fails, or scores no lesson, writes nothing for the answers it should score: each is
    /// a failure (looked at again next run), its cost counted; a void needs no score and is written.
    #[test]
    fn an_unscored_answer_is_a_failure_and_its_cost_counts() {
        let d = temp("unscored");
        let lessons = d.join("lessons.jsonl");
        let (a, b) = (challenge("A", "Is the budget drained?"), challenge("B", "Is the cache flushed?"));
        let jobs = vec![job(&a, "pa"), job(&b, "pb")];
        let ask = |p: &str, _: &Value| Some((if p == "pa" { three() } else { json!({"candidates": []}) }, Some(0.01)));
        let broken = |_: &Path, _: Window, _: &HashMap<String, Probed>| -> Result<Scored, ReplayError> { Err(ReplayError::NoStore(d.clone())) };
        let r = fill(&batch(&lessons), &jobs, &ask, &broken, 2);
        assert_eq!((r.written(), r.not_narrowed, r.failed.len()), (0, 1, 1), "{r:?}");
        assert!(matches!(r.failed[0].1, RewordError::Score(_)), "{:?}", r.failed);
        assert!((r.cost_usd - 0.02).abs() < 1e-12);
        let empty = |_: &Path, _: Window, _: &HashMap<String, Probed>| -> Result<Scored, ReplayError> { Ok(Scored::default()) };
        let r = fill(&batch(&lessons), &jobs[..1], &ask, &empty, 1);
        assert!(matches!(r.failed[..], [(_, RewordError::Unscored)]), "{:?}", r.failed);
        assert_eq!(tried(&read(&lessons)), Tried { not_narrowed: 1, ..Tried::default() }, "only the void is written");
        let _ = std::fs::remove_dir_all(d);
    }

    /// Stage 2 writes a scored line only on stage 1's evidence. Candidates scored for another wording
    /// than the one asked about, or not every candidate scored, are unscored; a replay that judges other
    /// channels than stage 1, or none, and a stored wording the replay no longer reaches at any "came up"
    /// delivery (though it has some) write nothing. Each case passes every other guard, so each guard
    /// alone stops its write. Each is a failure (exit 1, counted in the summary): nothing settles the
    /// wording, so the next run looks at the lesson again; its cost counts. On the same evidence the line
    /// is written.
    #[test]
    fn stage_two_writes_nothing_without_stage_one_s_evidence() {
        let d = temp("evidence");
        let lessons = d.join("lessons.jsonl");
        let a = challenge("A", "Is the budget drained?");
        let jobs = vec![job(&a, "pa")];
        let ask = |_: &str, _: &Value| Some((three(), Some(0.01)));
        let calls = Calls::default();
        let fine = replay(&calls, &["A"], true);
        let base = &fine;
        let edited = |edit: fn(&mut LessonScores)| {
            move |h: &Path, w: Window, asked: &HashMap<String, Probed>| -> Result<Scored, ReplayError> {
                let mut s = base(h, w, asked)?;
                s.lessons.values_mut().for_each(edit);
                Ok(s)
            }
        };
        let other_base = edited(|l| l.base = "A@v9#00".into());
        let unreached = edited(|l| l.a.up = reach(3, 0, 0));
        let short = edited(|l| {
            l.candidates.pop();
        });
        let blind = replay(&calls, &["A"], false);
        type Case<'s> = (&'s str, Scorer<'s>, Vec<Channel>, fn(&RewordError) -> bool);
        let cases: [Case; 5] = [
            ("another wording", &other_base, vec![Channel::Live], |e| matches!(e, RewordError::Unscored)),
            ("a candidate unscored", &short, vec![Channel::Live], |e| matches!(e, RewordError::Unscored)),
            ("other judged channels", &fine, vec![Channel::Early], |e| matches!(e, RewordError::Judged)),
            ("no judged channel", &blind, vec![Channel::Live], |e| matches!(e, RewordError::Judged)),
            ("up deliveries, none reached", &unreached, vec![Channel::Live], |e| matches!(e, RewordError::NoEvidence)),
        ];
        for (why, score, judged, is) in cases {
            let r = fill(&Batch { judged, ..batch(&lessons) }, &jobs, &ask, score, 1);
            assert!(matches!(&r.failed[..], [(id, e)] if id == "A" && is(e)), "{why}: {:?}", r.failed);
            assert_eq!((r.written(), r.kept, r.probe_of), (0, 0, 0), "{why}");
            assert!((r.cost_usd - 0.01).abs() < 1e-12, "{why}");
            assert!(read(&lessons).is_empty(), "{why}: nothing written, so nothing settles the wording");
            assert!(summary(&r).contains("; 1 failed (nothing written; see stderr); $0.0100"), "{why}: {}", summary(&r));
            assert_eq!(applied(&r), 1, "{why}");
        }
        let r = fill(&batch(&lessons), &jobs, &ask, &fine, 1);
        assert_eq!((r.written(), r.failed.len(), r.probe_of), (1, 0, 1), "{r:?}");
        assert!(!summary(&r).contains("failed"), "{}", summary(&r));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Stage 1's evidence is a replayable "came up" delivery: a lesson whose stored wording the replay
    /// reaches at no `up` delivery (though it has some), one without any, and one scored for another
    /// wording are `NoEvidence`; one reached at an `up` delivery is asked; without a judged channel
    /// nobody is.
    #[test]
    fn evidence_is_an_up_delivery_the_stored_wording_reaches() {
        let all = [challenge("L1", "q1?"), challenge("L2", "q2?"), challenge("L3", "q3?"), challenge("L4", "q4?")];
        let flags = || all.iter().map(|c| Flag { id: c.id.as_str(), tally: Tally::default(), p: 1.0 }).collect::<Vec<_>>();
        let of = |c: &Challenge, up| (c.id.clone(), LessonScores { base: c.ver(), a: score(up, (5, 5, 5), 0), ..LessonScores::default() });
        let mut lessons: BTreeMap<String, LessonScores> =
            [of(&all[0], (3, 0, 0)), of(&all[1], (3, 1, 1)), of(&all[2], (0, 0, 0)), of(&all[3], (3, 3, 3))].into();
        if let Some(l) = lessons.get_mut("L4") {
            l.base = "L4@v9#00".into();
        }
        let scored = Scored { judged: vec![Channel::Live], lessons, ..Scored::default() };
        let mut rows = plan(&all, flags(), "");
        sift(&mut rows, &scored);
        let states: Vec<State> = rows.iter().map(|r| r.state).collect();
        assert_eq!(states, [State::NoEvidence, State::Ask, State::NoEvidence, State::NoEvidence]);
        let mut rows = plan(&all, flags(), "");
        sift(&mut rows, &Scored { judged: Vec::new(), ..scored });
        assert!(rows.iter().all(|r| r.state == State::NoEvidence));
    }

    /// A concurrent run that settles the wording while the model answers races the answer: nothing
    /// written, counted apart from the dropped ones, no probe counted; the summary tells the two apart.
    #[test]
    fn an_answer_a_concurrent_run_settled_first_is_raced() {
        let d = temp("raced");
        let lessons = d.join("lessons.jsonl");
        let a = challenge("A", "Is the budget drained?");
        let jobs = vec![job(&a, "pa")];
        let b = batch(&lessons);
        let w = Written {
            id: "A",
            base: &jobs[0].base,
            ms: 1,
            model: "m",
            before: b.split.before,
            copied: true,
            void: Some(Void::NotNarrowed),
            ..Written::default()
        };
        let theirs = serde_json::to_string(&w).unwrap();
        let ask = |_: &str, _: &Value| {
            learn::append_line(&beside(&lessons), &theirs).unwrap();
            Some((three(), Some(0.01)))
        };
        let calls = Calls::default();
        let r = fill(&b, &jobs, &ask, &replay(&calls, &["A"], true), 1);
        assert_eq!((r.written(), r.raced, r.dropped, r.erased, r.failed.len()), (0, 1, 0, 0, 0), "{r:?}");
        assert_eq!((r.probe_wins, r.probe_of), (0, 0));
        assert_eq!(lines(&read(&lessons)).count(), 1, "their line alone");
        let s = summary(&r);
        assert!(s.contains("; 0 dropped (an erase since its prompt was read changed it") && s.contains("; 1 raced (another run settled the wording"), "{s}");
        assert!(s.starts_with("chosen for 0 of 1 asked lessons") && s.contains("for 0 of 0 lessons with a scored line"), "{s}");
        // Raced is read before stage 2's error: a replay without A's evidence still races, never fails.
        let r = fill(&b, &jobs, &ask, &replay(&calls, &[], true), 1);
        assert_eq!((r.written(), r.raced, r.failed.len()), (0, 1, 0), "{r:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// An erase that came between the plan and the call (here by text: a reason holding the phrase gone
    /// from the outcome log, lesson B gone whole) changes the erases: every prompt is read again from the
    /// store as the erase left it, B is not asked, and A's prompt no longer holds the phrase.
    #[test]
    fn an_erase_between_plan_and_call_rebuilds_the_prompts() {
        let d = temp("rebuild");
        let lessons = d.join("lessons.jsonl");
        let lesson = |id: &str, q: &str| json!({"id": id, "origin_ms": 1, "version": 1, "question": q, "consequence": "the budget leaks"}).to_string();
        std::fs::write(&lessons, [lesson("A", "Is the budget drained?"), lesson("B", "Is the cache flushed?")].join("\n") + "\n").unwrap();
        let log = [
            verdict(outcome::NOT_ARISEN, &["A"], 1, "stop", &["the zebra phrase came by"]),
            verdict(outcome::NOT_ARISEN, &["A"], 2, "stop", &["only docs were edited"]),
        ];
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        // The plan's split, which a prompt read again keeps: no copied prefix, every verdict.
        let b = Batch { split: Split { skip: 0, before: None }, ..batch(&lessons) };
        let (text, all) = (std::fs::read_to_string(d.join("outcomes.jsonl")).unwrap(), current(&lessons));
        let e = verdicts(&text, None, 0);
        let jobs: Vec<Job> = all.iter().map(|c| Job { prompt: prompt_of(c, &e, &HashMap::new(), &[], usize::MAX), ..job(c, "") }).collect();
        assert!(jobs[0].prompt.contains("zebra phrase"), "{}", jobs[0].prompt);
        // The erase: the phrase's reason and lesson B gone, its record appended.
        std::fs::write(d.join("outcomes.jsonl"), log[1].clone() + "\n").unwrap();
        std::fs::write(&lessons, lesson("A", "Is the budget drained?") + "\n").unwrap();
        let rec = crate::forget::Record { kind: crate::forget::KIND, ms: 1, by: "ann@example.com".into(), lessons: vec!["B".into()], ..Default::default() };
        learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
        let sent = Mutex::new(Vec::<String>::new());
        let ask = |p: &str, _: &Value| {
            sent.lock().unwrap().push(p.to_string());
            Some((three(), None))
        };
        let calls = Calls::default();
        let r = fill(&b, &jobs, &ask, &replay(&calls, &["A"], true), 1);
        let sent = sent.into_inner().unwrap();
        assert_eq!(sent.len(), 1, "B is not asked: {sent:?}");
        assert!(!sent[0].contains("zebra phrase") && sent[0].contains("- only docs were edited"), "{}", sent[0]);
        assert_eq!((r.written(), r.erased, r.dropped, r.failed.len()), (1, 1, 0, 0));
        assert!(summary(&r).starts_with("chosen for 1 of 1 asked lessons"), "B, erased before its call, was not asked: {}", summary(&r));
        let _ = std::fs::remove_dir_all(d);
    }

    /// An unusable answer is written as an `unusable` void line, which settles nothing: the lesson is
    /// planned again next run (`an_unusable_void_is_no_answer_and_is_asked_again`). A paid answer whose
    /// line cannot be written still counts its cost.
    #[test]
    fn an_unusable_answer_is_a_void_and_every_paid_answer_is_counted() {
        let d = temp("unusable");
        let lessons = d.join("lessons.jsonl");
        let a = challenge("A", "Is the budget drained?");
        let jobs = vec![job(&a, "pa")];
        let ask = |_: &str, _: &Value| {
            Some((json!({"candidates": [{"direction": "narrow", "question": " ", "facets": [], "consequence": "", "why": ""}]}), Some(0.05)))
        };
        let calls = Calls::default();
        let r = fill(&batch(&lessons), &jobs, &ask, &replay(&calls, &["A"], true), 1);
        assert_eq!((r.written(), r.unusable, r.failed.len()), (0, 1, 0));
        assert!(calls.lock().unwrap().is_empty(), "nothing to score");
        assert!((r.cost_usd - 0.05).abs() < 1e-12);
        let text = read(&lessons);
        assert_eq!(tried(&text), Tried { unusable: 1, ..Tried::default() });
        // The line cannot be appended (variants.jsonl is a directory): failed, its cost counted.
        let d2 = temp("unwritable");
        std::fs::create_dir_all(d2.join(FILE)).unwrap();
        let r = fill(&batch(&d2.join("lessons.jsonl")), &jobs, &ask, &replay(&calls, &["A"], true), 1);
        assert_eq!(r.failed.len(), 1);
        assert!(matches!(&r.failed[0].1, RewordError::Write { path, .. } if *path == d2.join(FILE)), "{:?}", r.failed);
        assert!(r.failed[0].1.to_string().starts_with(&format!("cannot append to {}: ", d2.join(FILE).display())), "{}", r.failed[0].1);
        assert!((r.cost_usd - 0.05).abs() < 1e-12, "the paid answer counts: {}", r.cost_usd);
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_dir_all(d2);
    }

    fn with_cutoff(before: Option<i64>, copied: bool, void: Option<Void>) -> String {
        let w = Written { id: "L1", base: "L1@v1#aa", question: "q?", ms: 1, model: "m", before, copied, void, ..Written::default() };
        serde_json::to_string(&w).unwrap()
    }

    /// The store's lines decide the cutoff once one records it: `--before` may only repeat it, the copied
    /// prefix must match, and lines of two cutoffs (or of both copied kinds) are refused; lines without
    /// one (written before borg recorded it) are passed over.
    #[test]
    fn a_recorded_cutoff_is_the_only_one_a_store_takes() {
        let log: String = (0..10).map(|i| verdict(outcome::NOT_ARISEN, &["L1"], 100 * i, "stop", &["r"]) + "\n").collect();
        assert_eq!(cutoff(&log, None, None, None, 999), Ok((Split { skip: 0, before: Some(999) }, Source::Now)), "the moment of the run");
        assert_eq!(cutoff(&log, None, Some(5), None, 999), Ok((Split { skip: 0, before: Some(5) }, Source::Given)));
        let other: String = log.lines().take(2).map(|l| format!("{l}\n")).collect();
        assert_eq!(cutoff(&log, Some(&other), None, None, 999), Ok((Split { skip: 2, before: Some(999) }, Source::Now)));
        let text = [with_cutoff(None, false, None), with_cutoff(Some(300), false, Some(Void::Unusable)), with_cutoff(Some(300), false, None)].join("\n");
        let r = recorded(&text).unwrap();
        assert_eq!(r, Some(Recorded { before: 300, copied: false }));
        assert_eq!(cutoff(&log, None, None, r, 999), Ok((Split { skip: 0, before: Some(300) }, Source::Recorded)), "not the split of the grown log");
        assert_eq!(cutoff(&log, None, Some(300), r, 999), Ok((Split { skip: 0, before: Some(300) }, Source::Recorded)));
        assert_eq!(cutoff(&log, None, Some(700), r, 999), Err(CutoffError::Mismatch { given: 700, recorded: 300 }));
        assert_eq!(cutoff(&log, Some(&other), None, r, 999), Err(CutoffError::CopiedNew));
        let copied = Some(Recorded { before: 300, copied: true });
        assert_eq!(cutoff(&log, None, None, copied, 999), Err(CutoffError::CopiedMissing));
        assert_eq!(cutoff(&log, Some(&other), None, copied, 999), Ok((Split { skip: 2, before: Some(300) }, Source::Recorded)));
        assert_eq!(
            recorded(&[with_cutoff(Some(300), false, None), with_cutoff(Some(200), false, None)].join("\n")),
            Err(CutoffError::Mixed { a: 200, b: 300 })
        );
        assert_eq!(recorded(&[with_cutoff(Some(300), false, None), with_cutoff(Some(300), true, None)].join("\n")), Err(CutoffError::MixedCopied));
        assert_eq!(recorded(&with_cutoff(None, false, None)), Ok(None));
    }

    /// The void rule's share is not narrowed + paraphrase over the answered lines; an unusable void is
    /// no answer: listed apart, and its lesson is planned again, while a counted void settles it.
    #[test]
    fn an_unusable_void_is_no_answer_and_is_asked_again() {
        let t = Tried { variants: 1, kept: 1, not_narrowed: 1, paraphrase: 1, unusable: 6 };
        assert_eq!((t.answered(), t.void(), t.void_share()), (4, 2, Some(0.5)));
        assert_eq!(Tried { unusable: 3, ..Tried::default() }.void_share(), None);
        assert!(
            void_line(t)
                .starts_with("void so far: 2 of 4 answered (50%; the track stops above 30%: 1 not narrowed, 1 paraphrase); 1 kept apart; 6 unusable apart"),
            "{}",
            void_line(t)
        );
        let c = challenge("L1", "Is the budget drained?");
        let all = [c.clone()];
        let flags = || vec![Flag { id: "L1", tally: Tally::default(), p: 1.0 }];
        let of = |void| line("L1", &c.ver(), "", 1, Some(void));
        let p = plan(&all, flags(), &of(Void::Unusable));
        assert_eq!(p[0].state, State::Ask, "asked again");
        for settled in [Void::NotNarrowed, Void::Paraphrase, Void::Kept] {
            let p = plan(&all, flags(), &[of(Void::Unusable), of(settled)].join("\n"));
            assert_eq!(p[0].state, State::Settled, "{settled:?}");
        }
    }

    /// Two reads of the same erase files are the same erases, though two values: an answer whose prompt
    /// was read after one is written, not dropped, and the prompts are not read again from the store
    /// (here the lesson is in none, so reading again would drop it).
    #[test]
    fn two_reads_of_the_same_erases_are_the_same_erases() {
        let d = temp("same");
        let lessons = d.join("lessons.jsonl");
        let rec = crate::forget::Record { kind: crate::forget::KIND, ms: 1, by: "ann@example.com".into(), lessons: vec!["Z".into()], ..Default::default() };
        learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
        let own = Arc::new(Erased::read(&d));
        assert!(!Arc::ptr_eq(&own, &Erased::current_beside(&lessons)) && same(&own, &Erased::current_beside(&lessons)));
        let a = challenge("A", "Is the budget drained?");
        let jobs = vec![job(&a, "pa")];
        let ask = |_: &str, _: &Value| Some((json!({"candidates": []}), None));
        let calls = Calls::default();
        let r = fill(&Batch { erased: own, ..batch(&lessons) }, &jobs, &ask, &replay(&calls, &[], true), 1);
        assert_eq!((r.not_narrowed, r.erased, r.dropped), (1, 0, 0));
        let _ = std::fs::remove_dir_all(d);
    }

    /// An answer may join the lines only when they record its cutoff and copied prefix (or none yet) and
    /// no line settles its (id, wording) yet: an older wording's line and an unusable void do not.
    #[test]
    fn an_answer_joins_only_lines_of_its_cutoff_and_unsettled_wordings() {
        let c: Challenge = serde_json::from_value(json!({"id": "A", "origin_ms": 1, "version": 1, "question": "Is A drained?", "consequence": "c"})).unwrap();
        let job = job(&c, "p");
        let at = |before: i64| Split { skip: 0, before: Some(before) };
        let line = |id: &str, base: &str, before: i64, void: Option<&str>| {
            let mut l = json!({"id": id, "base": base, "question": "q", "consequence": "c", "why": "w", "ms": 1, "model": "m", "usd": 0.0, "before": before, "copied": false, "attempt": ATTEMPT});
            if let Some(v) = void {
                l = json!({"id": id, "base": base, "ms": 1, "model": "m", "usd": 0.0, "before": before, "copied": false, "void": v, "attempt": ATTEMPT});
            }
            l.to_string() + "\n"
        };
        assert!(fits("", &job, &at(500)), "an empty file takes any cutoff");
        assert!(fits(&line("B", "B@v1#0", 500, None), &job, &at(500)));
        assert!(!fits(&line("B", "B@v1#0", 400, None), &job, &at(500)), "a concurrent run's cutoff: dropped");
        assert!(!fits(&line("B", "B@v1#0", 500, None), &job, &Split { skip: 3, before: Some(500) }), "a copied prefix the file does not record");
        assert!(!fits(&line("A", &job.base, 500, None), &job, &at(500)), "its wording is settled already");
        assert!(!fits(&line("A", &job.base, 500, Some("paraphrase")), &job, &at(500)), "a counted void settles it too");
        assert!(fits(&line("A", &job.base, 500, Some("unusable")), &job, &at(500)), "an unusable void does not");
        assert!(fits(&line("A", "A@v0#0", 500, None), &job, &at(500)), "an older wording's line does not");
    }

    /// An answer dropped because an erase landed is a success for giving up: after it, three failures
    /// do not stop the run, and the next lesson is asked.
    #[test]
    fn a_dropped_answer_is_a_success_for_giving_up() {
        let d = temp("dropped");
        let lessons = d.join("lessons.jsonl");
        let ids = ["A", "B", "C", "D", "E"];
        let text: String = ids
            .iter()
            .map(|id| json!({"id": id, "origin_ms": 1, "version": 1, "question": format!("Is {id} drained?"), "consequence": "c"}).to_string() + "\n")
            .collect();
        std::fs::write(&lessons, text).unwrap();
        let all = current(&lessons);
        let jobs: Vec<Job> = all.iter().map(|c| job(c, "p")).collect();
        let calls = AtomicUsize::new(0);
        let ask = |_: &str, _: &Value| {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                let rec =
                    crate::forget::Record { kind: crate::forget::KIND, ms: 1, by: "ann@example.com".into(), lessons: vec!["Z".into()], ..Default::default() };
                learn::append_line(&d.join(crate::forget::FILE), &serde_json::to_string(&rec).unwrap()).unwrap();
            }
            (n == 0 || n > crate::runner::MAX_FAILURES).then(|| (json!({"candidates": []}), None))
        };
        let scored = Calls::default();
        let r = fill(&batch(&lessons), &jobs, &ask, &replay(&scored, &[], true), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 5, "the last lesson is asked: {r:?}");
        assert_eq!((r.dropped, r.failed.len(), r.not_narrowed), (1, 3, 1));
        let _ = std::fs::remove_dir_all(d);
    }

    /// A prompt read again after an erase leaves out the copied prefix the plan left out (`Split::skip`).
    #[test]
    fn a_prompt_read_again_keeps_the_copied_prefix_out() {
        let d = temp("again-skip");
        let lessons = d.join("lessons.jsonl");
        let lesson = json!({"id": "A", "origin_ms": 1, "version": 1, "question": "Is the budget drained?", "consequence": "c"}).to_string();
        std::fs::write(&lessons, lesson + "\n").unwrap();
        let log = [verdict(outcome::NOT_ARISEN, &["A"], 1, "stop", &["a copied reason"]), verdict(outcome::NOT_ARISEN, &["A"], 2, "stop", &["its own reason"])];
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        let all = current(&lessons);
        let jobs = [Job { matched: vec!["budget".into()], ..job(&all[0], "") }];
        let b = Batch { split: Split { skip: 1, before: None }, ..batch(&lessons) };
        let again = prompts_now(&b, &jobs).unwrap().again.unwrap();
        assert!(again["A"].contains("- its own reason") && !again["A"].contains("a copied reason"), "{}", again["A"]);
        assert!(again["A"].contains("(every candidate must keep them)\nbudget\n"), "the matched words of stage 1 are kept: {}", again["A"]);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A store with two too-broad lessons (`Lbroad`, `Lbroad2`: 1 arisen of 10 each) and a fine one
    /// (`Lfine`: 18 of 20), so θ̄ = 0.5 and only the broad two are flagged.
    fn broad_store(name: &str) -> PathBuf {
        let d = temp(name);
        let lesson = |id: &str, q: &str| {
            json!({"id": id, "origin_ms": 1, "version": 1, "question": q, "facets": ["budget place"], "consequence": "the budget leaks"}).to_string()
        };
        let lessons = [
            lesson("Lbroad", "Is the budget place drained with an explicit consumer?"),
            lesson("Lbroad2", "Is the cache invalidated after every write?"),
            lesson("Lfine", "Is the websocket send lock held across an await?"),
        ];
        std::fs::write(d.join("lessons.jsonl"), lessons.join("\n") + "\n").unwrap();
        let mut log = Vec::new();
        for id in ["Lbroad", "Lbroad2"] {
            log.push(verdict(outcome::CHANGED, &[id], 10, "live", &["the agent reset a budget in a retry loop"]));
            log.extend((0..9).map(|i| verdict(outcome::NOT_ARISEN, &[id], 20 + i, "early", &["only docs were edited"])));
        }
        log.extend((0..18).map(|i| verdict(outcome::CHANGED, &["Lfine"], 40 + i, "stop", &["the lock was released first"])));
        log.extend((0..2).map(|i| verdict(outcome::NOT_ARISEN, &["Lfine"], 60 + i, "stop", &["no websocket code"])));
        std::fs::write(d.join("outcomes.jsonl"), log.join("\n") + "\n").unwrap();
        d
    }

    /// The command at T = 1000 with the fake model `ask` and the fake replay `score`.
    fn run_at(lessons: &Path, apply: bool, ask: AskIn, score: Scorer) -> i32 {
        let a = Args { apply, ..Args::default() };
        run(lessons, &a, &Env { ask, score, room: usize::MAX, now: 1000, model: "claude:m" })
    }

    /// Stage 1 reads the evidence at 0 tokens, a dry run asks nothing; with no judged channel nothing is
    /// asked; a lesson without a "came up" delivery on a judged channel is `no_evidence`: never asked,
    /// nothing written. With `--apply` the asked lesson's candidates are scored in one replay over the
    /// window before T, the winner is written with every candidate, and a second run asks nothing.
    #[test]
    fn the_evidence_decides_who_is_asked_and_the_replay_what_is_kept() {
        let d = broad_store("run");
        let lessons = d.join("lessons.jsonl");
        let prompts = Mutex::new(Vec::<String>::new());
        let ask = |_: &Path, p: &str, _: &Value| {
            prompts.lock().unwrap().push(p.to_string());
            Some((three(), Some(0.02)))
        };
        let calls = Calls::default();
        // No judged channel: nobody is asked, though both have evidence.
        assert_eq!(run_at(&lessons, true, &ask, &replay(&calls, &["Lbroad", "Lbroad2"], false)), 0);
        assert!(prompts.lock().unwrap().is_empty() && read(&lessons).is_empty(), "no judged channel: no call, no line");
        let first = calls.lock().unwrap().remove(0);
        assert!(first.values().all(|p| p.candidates.is_empty()) && first.len() == 2, "stage 1 scores the stored wordings alone: {first:?}");
        // A dry run: stage 1 alone.
        assert_eq!(run_at(&lessons, false, &ask, &replay(&calls, &["Lbroad"], true)), 0);
        assert!(prompts.lock().unwrap().is_empty() && read(&lessons).is_empty(), "a dry run asks and writes nothing");
        assert_eq!(calls.lock().unwrap().len(), 1);
        calls.lock().unwrap().clear();

        assert_eq!(run_at(&lessons, true, &ask, &replay(&calls, &["Lbroad"], true)), 0);
        let sent = prompts.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "Lbroad2 has no evidence: not asked");
        assert!(sent[0].contains("question: Is the budget place drained") && sent[0].contains("must keep them)\nbudget\n"), "{}", sent[0]);
        let calls_made = calls.lock().unwrap().clone();
        assert_eq!(calls_made.len(), 2, "stage 1 and one stage-2 replay");
        assert_eq!(calls_made[1].keys().collect::<Vec<_>>(), ["Lbroad"]);
        let text = read(&lessons);
        let all: Vec<Line> = lines(&text).collect();
        assert_eq!(all.len(), 1, "nothing written for the lesson without evidence: {text}");
        assert_eq!((all[0].id.as_ref(), all[0].chosen, all[0].direction, all[0].before), ("Lbroad", Some(1), Some(Direction::Broaden), Some(1000)));
        assert_eq!(all[0].candidates.len(), 3);

        // Settled for its wording: the next run asks nothing, and scores only the lesson still open.
        calls.lock().unwrap().clear();
        assert_eq!(run_at(&lessons, true, &ask, &replay(&calls, &["Lbroad"], true)), 0);
        assert_eq!(prompts.lock().unwrap().len(), 1);
        assert_eq!(calls.lock().unwrap()[0].keys().collect::<Vec<_>>(), ["Lbroad2"]);
        assert_eq!(lines(&read(&lessons)).count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    /// The training window is the 28 days before T.
    #[test]
    fn the_training_window_is_the_days_before_the_cutoff() {
        let day = crate::clock::DAY_MS;
        assert_eq!(window(Some(30 * day), 0), Window { from_ms: 2 * day, to_ms: 30 * day });
        assert_eq!(window(None, 5), Window { from_ms: 5 - TRAIN_DAYS * day, to_ms: 5 });
    }
}
