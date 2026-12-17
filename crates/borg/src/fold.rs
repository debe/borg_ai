//! The drone's declaration lines (`<id>: applies`, `<id>: skip`), recognised for the screen: one grammar
//! for every harness's display fold (Claude Code's `MessageDisplay` hook, the omp and opencode
//! adapters' renderers, which carry a copy of `adapters/conformance/fold.ts`). Display only: what the
//! model wrote, the stored transcript and what borg learns from it never pass through here. Learning
//! reads the stored message with [`crate::memory::declared`], which stays the label-free reader. On every
//! FOLD line of the shared fixture `tests/fixtures/declarations.txt`, `declared` reads the same verdict
//! for each id (memory.rs's test holds both to it). Two forms read differently: a line naming one id
//! twice (`L0a1b2c3d-17: skip (L0a1b2c3d-17 applies elsewhere)`: the fold reads the item, `declared` the
//! last mention), and a separator so long that the word ends past the 16 characters `declared` looks at
//! after the id.
//!
//! # The grammar
//!
//! A declaration line is a line whose whole content, trimmed, is:
//!
//! ```text
//! line    = [bullet] item { gap item } [gap] ["."]
//! gap     = (ws | "," | ";")+
//! bullet  = ("-" | "*" | "+" | "•" | digits ("." | ")")) ws+
//! item    = open* token sep verdict [ws* reason] ["." close+ | close*]   `**<id>: applies.**`
//! open    = "*" | "`" | "["
//! close   = "*" | "`"
//! sep     = ("]" | "`" | "*" | ":" | "-" | "–" | ws)+       what `declared` skips between id and word
//! verdict = "applies" | "apply" | "skip"                   any case, then no letter, digit, "_" or "-"
//! reason  = "(" … ")"                                       balanced, closed on the line
//! ```
//!
//! A `token` is an id one of borg's producers makes, in that producer's shape, with at least one ASCII
//! digit:
//!
//! - `L` + an episode id (learn.rs `lesson_id`), in one of its producers' shapes and no other:
//!   - `<session8>-<ms>` (a prompt's correction: the hook, the transcript sweep; learn.rs
//!     `transcript_id`) and `<session8>-T<call>` (a tool call's, `<call>` the harness's id of it);
//!   - `no-<session8>-<ms>` (a veto, veto.rs `episode_id`) and `correct-<session8>-<ms>` (a moved
//!     correction, moves.rs `record_correction`);
//!   - `V<run>#<n>` and a loose run's `V<run>#<agent>.<n>` (a review finding, `review_fix.rs`
//!     `finding_id` and `Finding::episode_id`), each run in its producer's shape: a Claude Code
//!     workflow's `wf_<uuid12>` (its `runId`, a UUID's first 12 chars), an omp session's directory
//!     `<time>_<uuid>` (`2026-10-28T10-00-00-000Z_…`) or an opencode session's `ses_<26>`, and a loose
//!     run's Claude Code `agents-<uuid>` or Codex `<uuid>`, whose `<agent>` is a Claude Code sub-agent's
//!     lowercase hex id or a Codex thread's UUID;
//!   - `R<commit10>-<fix10>` (a regret, notes/regret.rs `id_of`), ten lowercase hex digits each;
//!   - `~<scope>-T<call>` and `~<scope>-B<key>` (a Freehand fork's shared block).
//!
//!   `<session8>` is what `transcript_id` keeps of a session id, its first 8 chars: 8 lowercase hex
//!   digits (a UUID: Claude Code, Codex, omp) or `ses_` and 4 ASCII letters or digits (opencode).
//!   `<ms>` is digits. A harness whose session ids start otherwise adds its shape here.
//! - `HEX_IDS`: `queen-` + 16 lowercase hex digits (a queen decision's lesson, queen.rs
//!   `decision_key`), `q` + 8 (a veto's, queen's or reach's question), `I` + 12 (an imported lesson,
//!   `assimilate_dir.rs`);
//! - a Freehand block's id on its own, `~<scope>-T<call>` or `~<scope>-B<key>`, `<scope>` ASCII letters
//!   and digits;
//! - an expert claim `<label>-<version>:<n>`, the `n`-th change of a release anchored by its first artifact
//!   (expert.rs `release_claims`): `<label>` its ASCII letters lowercased, each `+` or `#` run one `-` (the
//!   slug of `c++`, `f#`), `v` when unlabelled; `<version>` two or three dot-separated numbers
//!   (`java-10.0.0:3`, `v-2.4.0:12`).
//!
//! Outside the expert form a token's body is ASCII letters, digits, `_`, `.`, `#`, `~` and `-`. Plain words
//! (`Tests`, `ci`, `step`, YAML's `skip: true`) are never tokens, and neither are words that merely start
//! with a producer's head and hold a digit (`I18n`, `L10n`, `L2`, `Q4`, `Linux-6`, `Level-3`, `L2-cache`,
//! `Logging-v2`, `LVM#2`, `LVersion#2`), nor a time, ratio, port or version before a colon (`10:30`, `16:9`, `localhost:8080`,
//! `v1:2`, `k8s:1`): none has a producer's shape. Nor is an id no producer in this tree makes, such as an
//! older borg's hand-named `Lrework-release-1-2-0.cli`: shown as written. The test
//! `every_producer_id_folds_and_no_look_alike_does` builds ids with the producers themselves and holds
//! the grammar to them.
//!
//! White space, wherever the grammar says `ws` or trims, is Unicode's `White_Space` (`char::is_whitespace`,
//! `str::trim`): U+0085 is, U+FEFF is not. The TypeScript fold reads it alike, never by JavaScript's `\s`.
//!
//! A line that does not match is not a declaration, and a malformed one (`id: applies-maybe`, `id:`,
//! `: skip`, a reason that never closes, prose after the word) is never read as one: every rule either
//! matches whole or the line stays as it is.
//!
//! A line still being streamed is not yet a line: `L0a1b2c3d-17: skip` is a declaration, but it may be the
//! start of `L0a1b2c3d-17: skipped …`. A fold that sees text as it streams judges only complete lines (ended by `\n`, or the
//! message's end); Claude Code's `MessageDisplay` sends whole lines.
//!
//! # Cost
//!
//! [`tally`] is one forward pass over the line's bytes with no backtracking (each byte is looked at a
//! bounded number of times: once by the run of the token, at most three verdict words of 7 bytes, once
//! by the reason's depth count) and no allocation. `fold`, the fold over a text the fixture's TEXT cases
//! hold (a test's reference; Claude Code's batches are folded by `harness::display`), is O(lines), one
//! pass, and allocates only its output, and only once a line folds.

use std::fmt;

/// What a declaration says of its lesson.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// `applies` or `apply`: the work changed for it.
    Applies,
    /// `skip`: it does not apply.
    Skip,
}

/// The verdict words, longest first where one starts another (`applies` before `apply`).
const WORDS: [(&str, Verdict); 3] = [("applies", Verdict::Applies), ("apply", Verdict::Applies), ("skip", Verdict::Skip)];

/// borg's hashed ids: a head and that many lowercase hex digits of a FNV-1a key (the module's grammar).
const HEX_IDS: [(&str, usize); 3] = [("queen-", 16), ("q", 8), ("I", 12)];

/// The ids a run of declaration lines answered, and how many of them applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Tally {
    pub(crate) answered: u32,
    pub(crate) applies: u32,
}

impl Tally {
    fn count(&mut self, v: Verdict) {
        self.answered = self.answered.saturating_add(1);
        if v == Verdict::Applies {
            self.applies = self.applies.saturating_add(1);
        }
    }

    /// `self` and `other`, summed.
    #[must_use]
    pub(crate) const fn plus(self, other: Tally) -> Tally {
        Tally { answered: self.answered.saturating_add(other.answered), applies: self.applies.saturating_add(other.applies) }
    }

    /// No id answered.
    #[must_use]
    pub(crate) const fn is_empty(self) -> bool {
        self.answered == 0
    }
}

/// The one line a run folds into: `borg · 3 answered (1 applies)`.
impl fmt::Display for Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "borg · {} answered ({} applies)", self.answered, self.applies)
    }
}

/// The ids `line` declares and their verdicts, when the whole line is a declaration line (the module's
/// grammar); None otherwise. `line` may keep its `\r` or `\n`.
#[must_use]
pub(crate) fn tally(line: &str) -> Option<Tally> {
    let mut t = Tally::default();
    scan(line, |_, v| t.count(v)).then_some(t)
}

/// [`tally`] with the ids, in the line's order: what a test compares with `declared`.
#[cfg(test)]
#[must_use]
pub(crate) fn items(line: &str) -> Option<Vec<(&str, Verdict)>> {
    let mut out = Vec::new();
    scan(line, |id, v| out.push((id, v))).then_some(out)
}

/// `text` with each maximal run of consecutive declaration lines ([`tally`]) replaced by one summary
/// line ([`Tally`]'s `Display`), which ends as the run's last line ended (`\n`, `\r\n`, or nothing for a
/// last line without one). Every other line stays byte for byte. None when no line is a declaration:
/// nothing to fold, the text stays as it is.
#[cfg(test)]
#[must_use]
pub(crate) fn fold(text: &str) -> Option<String> {
    let mut out: Option<String> = None;
    let (mut run, mut end, mut at) = (Tally::default(), "", 0);
    for piece in text.split_inclusive('\n') {
        let (line, term) = split_end(piece);
        match (tally(line), out.as_mut()) {
            (Some(t), Some(_)) => (run, end) = (run.plus(t), term),
            // The first fold: the lines before it are copied once, the ones after it as they come.
            (Some(t), None) => {
                let mut o = String::with_capacity(text.len());
                o.push_str(text.get(..at).unwrap_or_default());
                out = Some(o);
                (run, end) = (t, term);
            }
            (None, Some(o)) => {
                close(o, &mut run, end);
                o.push_str(piece);
            }
            (None, None) => {}
        }
        at += piece.len();
    }
    let mut out = out?;
    close(&mut out, &mut run, end);
    Some(out)
}

/// The line without its end (`\n` or `\r\n`), and that end.
#[cfg(test)]
fn split_end(piece: &str) -> (&str, &str) {
    let line = piece.strip_suffix('\n').map_or(piece, |l| l.strip_suffix('\r').unwrap_or(l));
    (line, &piece[line.len()..])
}

/// Ends a run: its summary and the end of its last line, then an empty run.
#[cfg(test)]
fn close(out: &mut String, run: &mut Tally, end: &str) {
    use std::fmt::Write as _;
    if !run.is_empty() {
        // Writing to a String cannot fail.
        let _ = write!(out, "{run}{end}");
        *run = Tally::default();
    }
}

/// Calls `on` for each item of `line` and says whether the whole line is a declaration line. On false,
/// the items already passed to `on` mean nothing.
fn scan<'a>(line: &'a str, mut on: impl FnMut(&'a str, Verdict)) -> bool {
    let mut c = Cursor { s: unbulleted(line.trim()), at: 0 };
    loop {
        let Some((id, v)) = c.item() else { return false };
        on(id, v);
        match c.next_item() {
            Some(true) => {}
            Some(false) => return true,
            None => return false,
        }
    }
}

/// `line` without a list bullet (`-`, `*`, `+`, `•`, `1.`, `1)`) and the space after it; a marker with no
/// space after it is not a bullet (`**bold**`, `-L0a1b2c3d-17`).
fn unbulleted(line: &str) -> &str {
    let numbered = || {
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        (rest.len() < line.len()).then(|| rest.strip_prefix(['.', ')'])).flatten()
    };
    match line.strip_prefix(['-', '*', '+', '•']).or_else(numbered) {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => line,
    }
}

/// A byte of a token's body outside the expert form.
const fn is_body(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'#' | b'~' | b'-')
}

/// Whether `t` is an id one of borg's producers makes (the module's grammar).
fn is_id(t: &str) -> bool {
    t.bytes().any(|b| b.is_ascii_digit()) && (is_lesson(t) || is_claim(t))
}

/// One of the producers' shapes outside the expert form: [`HEX_IDS`], `L` + an episode, a Freehand block.
fn is_lesson(t: &str) -> bool {
    let hashed = |&(head, n): &(&str, usize)| t.strip_prefix(head).is_some_and(|k| is_hex(k, n));
    HEX_IDS.iter().any(hashed) || t.strip_prefix('L').is_some_and(is_episode) || is_shared(t)
}

/// `s` is exactly `n` lowercase hex digits.
fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `s` is one or more ASCII digits.
fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// An episode's id after its lesson's `L`, in one of its producers' shapes (the module's grammar).
fn is_episode(b: &str) -> bool {
    if let Some(moved) = b.strip_prefix("no-").or_else(|| b.strip_prefix("correct-")) {
        return is_transcript(moved, false);
    }
    is_transcript(b, true) || b.strip_prefix('V').is_some_and(is_finding) || b.strip_prefix('R').is_some_and(is_regret) || is_shared(b)
}

/// learn.rs `transcript_id`'s shape: `<session8>-<ms>`, or with `calls` also `<session8>-T<call>`.
fn is_transcript(b: &str, calls: bool) -> bool {
    let (Some(s8), Some(key)) = (b.get(..8), b.get(8..).and_then(|k| k.strip_prefix('-'))) else { return false };
    let call = |k: &str| k.strip_prefix('T').is_some_and(|c| !c.is_empty() && c.bytes().all(is_body));
    is_session8(s8) && (is_number(key) || (calls && call(key)))
}

/// The first 8 chars of a session id: a UUID's (Claude Code, Codex, omp) or opencode's `ses_` and 4.
fn is_session8(s: &str) -> bool {
    is_hex(s, 8) || s.strip_prefix("ses_").is_some_and(|k| k.len() == 4 && k.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// A review finding's id after its episode's `V` (`review_fix.rs` `finding_id`): a run's `<run>#<n>`, or a
/// loose run's `<run>#<agent>.<n>`.
fn is_finding(f: &str) -> bool {
    let Some((run, k)) = f.split_once('#') else { return false };
    if is_loose_run(run) { k.split_once('.').is_some_and(|(agent, n)| is_agent(agent) && is_number(n)) } else { is_run(run) && is_number(k) }
}

/// The groups of a UUID's lowercase hex digits.
const UUID: [usize; 5] = [8, 4, 4, 4, 12];

/// `s` is groups of these lengths joined by `-`, each of chars `digit` accepts (`is_hex`, `is_digits`).
fn is_groups(s: &str, lens: &[usize], digit: fn(&str, usize) -> bool) -> bool {
    let mut parts = s.split('-');
    lens.iter().all(|&n| parts.next().is_some_and(|p| digit(p, n))) && parts.next().is_none()
}

/// `s` is exactly `n` ASCII digits.
fn is_digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
}

/// A loose run's id (harness `Run::loose`): Claude Code's plain sub-agents' `agents-<session>`
/// (harness/claude.rs `agent_runs`) or a Codex session's id, a session id being a UUID.
fn is_loose_run(r: &str) -> bool {
    is_groups(r.strip_prefix("agents-").unwrap_or(r), &UUID, is_hex)
}

/// Another run's id: a Claude Code workflow's `runId` (`wf_` and a UUID's first 12 chars), an opencode
/// session's id (`ses_` and 26 ASCII letters or digits) or an omp session's directory.
fn is_run(r: &str) -> bool {
    let opencode = |k: &str| k.len() == 26 && k.bytes().all(|b| b.is_ascii_alphanumeric());
    r.strip_prefix("wf_").is_some_and(|k| is_groups(k, &[8, 3], is_hex)) || r.strip_prefix("ses_").is_some_and(opencode) || is_omp_run(r)
}

/// An omp session's directory (harness/omp.rs `session_runs`): `<time>_<session>`, `<time>` its ISO time
/// with `:` and `.` as `-` (`2026-10-28T10-00-00-000Z`), `<session>` a UUID.
fn is_omp_run(r: &str) -> bool {
    let Some((time, session)) = r.split_once('_') else { return false };
    let Some((day, clock)) = time.strip_suffix('Z').and_then(|t| t.split_once('T')) else { return false };
    is_groups(day, &[4, 2, 2], is_digits) && is_groups(clock, &[2, 2, 2, 3], is_digits) && is_groups(session, &UUID, is_hex)
}

/// A loose run's agent in a finding's id: Claude Code's sub-agent's id (lowercase hex, its
/// `agent-<id>.jsonl`) or a Codex thread's UUID.
fn is_agent(a: &str) -> bool {
    (!a.is_empty() && is_hex(a, a.len())) || is_groups(a, &UUID, is_hex)
}

/// A regret's id after its episode's `R` (notes/regret.rs `id_of`): `<commit10>-<fix10>`.
fn is_regret(r: &str) -> bool {
    r.split_once('-').is_some_and(|(commit, fix)| is_hex(commit, 10) && is_hex(fix, 10))
}

/// A Freehand block's id: `~<scope>-T<call>` or `~<scope>-B<key>`, `<scope>` ASCII letters and digits.
fn is_shared(t: &str) -> bool {
    let Some(rest) = t.strip_prefix('~') else { return false };
    let scope = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    let key = rest.get(scope..).and_then(|r| r.strip_prefix("-T").or_else(|| r.strip_prefix("-B")));
    scope > 0 && key.is_some_and(|k| !k.is_empty() && k.bytes().all(is_body))
}

/// An expert claim: `<label>-<version>:<n>` (the module's grammar).
fn is_claim(t: &str) -> bool {
    let Some((anchor, n)) = t.rsplit_once(':') else { return false };
    let Some((label, version)) = anchor.rsplit_once('-') else { return false };
    let word = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase());
    let parts = version.split('.').count();
    label.split('-').all(word) && (2..=3).contains(&parts) && version.split('.').all(is_number) && is_number(n)
}

/// What `declared` skips between an id and its word.
fn is_sep(c: char) -> bool {
    matches!(c, ']' | '`' | '*' | ':' | '-' | '–') || c.is_whitespace()
}

/// A verdict word written onto its token (`L0a1b2c3d-17:applies`, `L0a1b2c3d-17-skip`): the token's run up to the word, and
/// the word's verdict, when the run ends in a word after a `:` or `-`.
fn attached(run: &str) -> Option<(&str, Verdict)> {
    WORDS.iter().find_map(|&(w, v)| {
        let cut = run.len().checked_sub(w.len())?;
        let (head, tail) = (run.get(..cut)?, run.get(cut..)?);
        (tail.eq_ignore_ascii_case(w) && head.ends_with([':', '-'])).then_some((head, v))
    })
}

/// A position in a trimmed, unbulleted line; it only moves forward, and only to char boundaries.
struct Cursor<'a> {
    s: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        self.s.get(self.at..).unwrap_or_default()
    }

    /// Moves past the chars that match `f`; how many bytes it moved.
    fn skip(&mut self, f: impl Fn(char) -> bool) -> usize {
        let rest = self.rest();
        let n = rest.len() - rest.trim_start_matches(f).len();
        self.at += n;
        n
    }

    /// One item: an id, its separator and verdict, an optional reason, closing markup.
    fn item(&mut self) -> Option<(&'a str, Verdict)> {
        self.skip(|c| matches!(c, '*' | '`' | '['));
        let start = self.at;
        self.skip(|c| c.is_ascii() && (is_body(c as u8) || c == ':'));
        let run = self.s.get(start..self.at)?;
        let (id, verdict) = if let Some((head, v)) = attached(run) {
            (head.trim_end_matches([':', '-']), v)
        } else {
            let id = run.trim_end_matches([':', '-']);
            (id, self.verdict(id.len() < run.len())?)
        };
        if !is_id(id) {
            return None;
        }
        self.reason()?;
        self.close();
        Some((id, verdict))
    }

    /// The closing markup after an item, a sentence's `.` first only when markup follows it
    /// (`**L0a1b2c3d-17: applies.**`); a `.` alone is the line's ([`Cursor::next_item`]).
    fn close(&mut self) {
        let rest = self.rest();
        if rest.strip_prefix('.').is_some_and(|r| r.starts_with(['*', '`'])) {
            self.at += 1;
        }
        self.skip(|c| matches!(c, '*' | '`'));
    }

    /// The separator and the verdict word after an id; `sep_seen`: the id's run already ended in one.
    fn verdict(&mut self, sep_seen: bool) -> Option<Verdict> {
        if self.skip(is_sep) == 0 && !sep_seen {
            return None;
        }
        let rest = self.rest();
        let &(w, v) = WORDS.iter().find(|(w, _)| rest.get(..w.len()).is_some_and(|h| h.eq_ignore_ascii_case(w)))?;
        let after = rest.get(w.len()..).and_then(|r| r.chars().next());
        if after.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            return None;
        }
        self.at += w.len();
        Some(v)
    }

    /// An optional `(reason)` after the word, balanced and closed on the line. None: one opens and never
    /// closes (a partial line, or not a declaration).
    fn reason(&mut self) -> Option<()> {
        let back = self.at;
        self.skip(char::is_whitespace);
        if !self.rest().starts_with('(') {
            self.at = back;
            return Some(());
        }
        let mut depth = 0usize;
        for (i, c) in self.rest().char_indices() {
            depth = match c {
                '(' => depth + 1,
                ')' => depth.saturating_sub(1),
                _ => depth,
            };
            if depth == 0 {
                self.at += i + c.len_utf8();
                return Some(());
            }
        }
        None
    }

    /// After an item: Some(true) when another follows (after a space, `,` or `;`), Some(false) at the
    /// line's end (or a final `.`), None when anything else follows.
    fn next_item(&mut self) -> Option<bool> {
        let gap = self.skip(|c| c.is_whitespace() || c == ',' || c == ';');
        match self.rest() {
            "" | "." => Some(false),
            _ => (gap > 0).then_some(true),
        }
    }
}

/// The shared fixture (`tests/fixtures/declarations.txt`), parsed: the cases every fold, Rust and
/// TypeScript, is held to.
#[cfg(test)]
pub(crate) mod fixture {
    use super::Verdict;

    pub const TEXT: &str = include_str!("../tests/fixtures/declarations.txt");

    #[derive(Debug)]
    pub enum Case {
        /// A declaration line, and the ids and verdicts it declares.
        Fold { ids: Vec<(String, Verdict)>, line: String },
        /// Not a declaration line.
        Keep(String),
        /// A text and its fold (None: nothing folds).
        Text { text: String, want: Option<String> },
    }

    /// The text of a field, its escapes (`\r`, `\n`, `\t`, `\\`, `\u{<hex>}`) undone.
    pub fn unescape(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('u') => out.push(code_point(&mut chars, s)),
                other => panic!("fixture: unknown escape \\{other:?} in {s:?}"),
            }
        }
        out
    }

    /// The char of a `\u{<hex>}` escape, after its `u`.
    fn code_point(chars: &mut std::str::Chars<'_>, s: &str) -> char {
        let rest = chars.as_str();
        let hex = rest.strip_prefix('{').and_then(|r| r.split_once('}')).map(|(h, _)| h);
        let c = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32);
        let (Some(hex), Some(c)) = (hex, c) else { panic!("fixture: a bad \\u escape in {s:?}") };
        *chars = rest[hex.len() + 2..].chars();
        c
    }

    fn verdict(id_v: &str) -> (String, Verdict) {
        let (id, v) = id_v.split_once('=').unwrap_or_else(|| panic!("fixture: {id_v:?} is no id=verdict"));
        let v = match v {
            "applies" => Verdict::Applies,
            "skip" => Verdict::Skip,
            _ => panic!("fixture: verdict {v:?}"),
        };
        (id.to_string(), v)
    }

    /// Every case, in the file's order.
    pub fn cases() -> Vec<Case> {
        let mut out = Vec::new();
        let mut text: Option<String> = None;
        for l in TEXT.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (tag, rest) = l.split_once('\t').unwrap_or((l, ""));
            assert!(text.is_none() || tag == "WANT", "fixture: a TEXT without its WANT before {l:?}");
            match tag {
                "FOLD" => {
                    let (ids, line) = rest.split_once('\t').unwrap_or_else(|| panic!("fixture: FOLD without ids: {l:?}"));
                    out.push(Case::Fold { ids: ids.split(' ').map(verdict).collect(), line: unescape(line) });
                }
                "KEEP" => out.push(Case::Keep(unescape(rest))),
                "TEXT" => text = Some(unescape(rest)),
                "WANT" => {
                    let text = text.take().unwrap_or_else(|| panic!("fixture: WANT without TEXT: {l:?}"));
                    out.push(Case::Text { text, want: (rest != "NONE").then(|| unescape(rest)) });
                }
                _ => panic!("fixture: unknown tag in {l:?}"),
            }
        }
        assert!(text.is_none(), "fixture: a TEXT without its WANT at the end");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{Case, cases};
    use super::*;

    #[test]
    fn every_fixture_case_folds_or_stays_as_the_fixture_says() {
        let (mut folds, mut keeps, mut texts) = (0, 0, 0);
        for case in cases() {
            match case {
                Case::Fold { ids, line } => {
                    let got = items(&line).unwrap_or_else(|| panic!("not read as a declaration: {line:?}"));
                    let want: Vec<(&str, Verdict)> = ids.iter().map(|(i, v)| (i.as_str(), *v)).collect();
                    assert_eq!(got, want, "{line:?}");
                    let t = tally(&line).unwrap_or_default();
                    assert_eq!(
                        (t.answered as usize, t.applies as usize),
                        (want.len(), want.iter().filter(|(_, v)| *v == Verdict::Applies).count()),
                        "{line:?}"
                    );
                    folds += 1;
                }
                Case::Keep(line) => {
                    assert_eq!(items(&line), None, "read as a declaration: {line:?}");
                    assert_eq!(fold(&line), None, "{line:?}");
                    keeps += 1;
                }
                Case::Text { text, want } => {
                    assert_eq!(fold(&text), want, "{text:?}");
                    texts += 1;
                }
            }
        }
        assert!(folds >= 40 && keeps >= 30 && texts >= 8, "the fixture lost cases: {folds} {keeps} {texts}");
    }

    #[test]
    fn a_fold_never_makes_a_line_out_of_nothing() {
        assert_eq!(fold(""), None);
        assert_eq!(fold("\n\n"), None);
        assert_eq!(fold("prose\nmore prose\n"), None);
        assert_eq!(fold("L0a1b2c3d-17: skip\n").as_deref(), Some("borg · 1 answered (0 applies)\n"));
        // Every kept byte stays where it was, around a fold.
        let text = "a\r\n\tb  \nL0a1b2c3d-17: applies\nc";
        assert_eq!(fold(text).as_deref(), Some("a\r\n\tb  \nborg · 1 answered (1 applies)\nc"));
    }

    #[test]
    fn a_declaration_cut_at_any_char_reads_as_a_prefix_of_itself_or_not_at_all() {
        // A declaration streamed and cut anywhere: either not a declaration, or the first of its items with
        // the same verdicts. (A cut can make one out of a line that is none, `L1a2b3c4d-17: skip` of `L1a2b3c4d-17: skipped`:
        // the module doc's reason to judge complete lines only.)
        let line = "- `L1a2b3c4d-17`: applies (reworded the test), `q9f8e7d6c`: skip";
        let whole = items(line);
        for (i, _) in line.char_indices().skip(1) {
            let part = &line[..i];
            if let Some(got) = items(part) {
                let want = whole.as_ref().map(|w| &w[..got.len()]);
                assert_eq!(Some(&got[..]), want, "{part:?}");
            }
        }
    }

    /// Words that hold a digit before a verdict word, and are no id: a time, a ratio, a version, a port,
    /// a numeronym, a word with a hyphen and a digit after a producer's head. A grammar wide enough to
    /// read any of them reads a sentence as a declaration.
    const LOOK_ALIKES: [&str; 33] = [
        "10:30 skip",
        "- 16:9 applies",
        "v1:2 skip",
        "http:80: skip",
        "k8s:1 skip",
        "3:1 apply",
        "I18n: skip",
        "L10n: applies",
        "Q4: skip",
        "localhost:8080: applies",
        "step2: skip",
        "Linux-6: applies",
        "- Level-3: skip",
        "LTS-2: applies",
        "Lock-1: skip",
        "L2-cache: skip",
        "Layer-7: applies",
        "Lab-1: applies",
        "- Line-2: skip",
        "Lesson-1: skip (later)",
        "L2-norm: skip",
        "- **Logging-v2**: skip",
        "Lambda-1: skip",
        "Lifecycle-2: skip",
        "LVersion-2: applies",
        "LVM#2: skip",
        "LVersion#2: applies",
        "- LVDS#1: skip",
        "LV1#2: skip",
        "LVolume#3.1: skip",
        "LVwf_1#3: skip",
        "LVses_ab12cd34#a1-b_2.3: skip",
        "LVagents-v2#a.1: skip",
    ];

    /// Ids built by borg's producers themselves: every head a declaration can name. (A Freehand block's
    /// `~<scope>-T…`/`-B…` has no producer in this tree; the fixture holds its shape.)
    fn producer_ids() -> Vec<String> {
        use crate::learn::{lesson_id, transcript_id};
        let (session, ms) = ("0a1b2c3d-4e5f-6789-abcd-ef0123456789", 1_765_432_100_000);
        let mut ids = vec![
            // A prompt's correction (the hook's id) and a tool call's, from Claude Code and opencode.
            lesson_id(&transcript_id(session, "", ms)),
            lesson_id(&transcript_id(session, "toolu_01AbCdEfGh2345", ms)),
            lesson_id(&transcript_id("ses_ab12cd34ef56", "prt_0a1b2c3d4e5f", ms)),
            // A veto, by `borg no` or found in a transcript (assimilate.rs calls the same builder).
            lesson_id(&crate::veto::episode_id(session, ms)),
        ];
        // `borg correct`'s episode, recorded into a store of its own.
        let store = scratch("producers");
        let said = crate::moves::Said { session: session.into(), words: "use a backoff, not a fixed sleep".into(), ms, ..Default::default() };
        let corrected = crate::moves::record_correction(&store, &said);
        let _ = std::fs::remove_dir_all(&store);
        ids.extend(corrected.ok().flatten().map(|e| lesson_id(&e.id)));
        // Review findings, one of each run kind (a loose run's named by its first agent).
        for run in runs() {
            let agent = run.agents.first().map(|a| a.id.clone()).unwrap_or_default();
            ids.push(lesson_id(&finding(&crate::review_fix::finding_id(&run, &agent, 7, || 0)).episode_id()));
        }
        // An expert's release claims: labelled, two labels at once, a `+` in a label, unlabelled.
        let log = "## Java 10.0.0 / Rust 11.0.0 (2026-11-02)\n- One.\n- Two.\n## C++ 1.2 (2026-10-01)\n- Three.\n## 2.4.0 (2026-09-01)\n- Four.\n";
        ids.extend(crate::expert::release_claim_ids(log));
        // An import's lesson and open decision, and the lesson the decision's answer becomes.
        // A regret: a later commit that fixed an earlier one's lines.
        let link = crate::notes::links::Link { commit: "9f8e7d6c5b4a39281706".into(), fix: "0a1b2c3d4e5f60718293".into(), ..Default::default() };
        ids.push(lesson_id(&crate::notes::regret::id_of(&link)));
        let (lessons, decisions) = imported();
        ids.extend(lessons.into_iter().map(|l| l.id));
        for d in decisions {
            ids.extend(crate::queen::lesson(&d, "keep it", "lead", ms, &[])["id"].as_str().map(String::from));
            ids.push(d.id);
        }
        ids
    }

    /// A directory of its own for one call: the tests that build the ids run at once in one process.
    fn scratch(what: &str) -> std::path::PathBuf {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("borg-fold-{what}-{}-{n}", std::process::id()))
    }

    /// A run of each kind a review finding is named by, read by its harness's reader where borg names it
    /// (Claude Code's plain sub-agents, an omp session, Codex's spawned agents), as the harness names it
    /// otherwise: Claude Code's workflow `runId` is `wf_${randomUUID().slice(0, 12)}`, and opencode's
    /// session id `ses_` + 12 hex digits of time + 14 base62.
    fn runs() -> Vec<crate::harness::Run> {
        use crate::harness::{Run, claude, codex, omp};
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let projects = scratch("runs");
        let agents = projects.join("-w-app/0a1b2c3d-4e5f-6789-abcd-ef0123456789/subagents");
        let _ = std::fs::create_dir_all(&agents).and_then(|()| std::fs::write(agents.join("agent-a0b1c2d3e4f5a6b7c.jsonl"), ""));
        let loose = claude::agent_runs(&projects, None, None);
        let _ = std::fs::remove_dir_all(&projects);
        let named = |id: &str| Run { id: id.into(), session: String::new(), name: String::new(), started: 0, loose: false, agents: Vec::new() };
        let uuid = "9f8e7d6c-5b4a-4392-8170-6f5e4d3c2b1a";
        let mut runs = vec![named(&format!("wf_{}", &uuid[..12])), named("ses_0a1b2c3d4e5fAbCdEfGhIjKlMn")];
        runs.extend(loose);
        runs.extend(omp::session_runs(&fixtures.join("review_fix/omp/sessions"), None, None).into_iter().take(1));
        runs.extend(codex::spawn_runs(&fixtures.join("codex/sessions"), None, None).into_iter().take(1));
        runs
    }

    fn finding(id: &str) -> crate::review_fix::Finding {
        crate::review_fix::Finding {
            id: id.into(),
            session: String::new(),
            run: String::new(),
            workflow: String::new(),
            agent: String::new(),
            ms: 0,
            cwd: String::new(),
            file: None,
            title: String::new(),
            detail: String::new(),
            severity: String::new(),
            verdict: crate::review_fix::Verdict::Confirmed,
            fixed: crate::review_fix::Fixed::Yes,
            task: String::new(),
            built: String::new(),
        }
    }

    fn imported() -> (Vec<crate::learn::Lesson>, Vec<crate::queen::Entry>) {
        use crate::assimilate_dir::{Chunk, Part, Provenance, build};
        let c = Chunk {
            part: Part::Knowledge,
            key: "docs/retry.md".into(),
            path: "docs/retry.md".into(),
            lines: vec![1, 2],
            text: "   1| Retry with backoff.\n   2| Who owns the broker?\n".into(),
            about: String::new(),
            sha: String::new(),
        };
        let v = serde_json::json!({
            "lessons": [{"question": "Does the retry back off?", "consequence": "the broker is hammered", "line": 1}],
            "open_decisions": [{"question": "Who owns the broker's retry budget?", "evidence": "line 2", "line": 2}],
        });
        build("retry-lib", "/src/retry-lib", &c, &v, &Provenance::default(), 1).unwrap_or_default()
    }

    /// The grammar's class guard: an id any producer makes folds in every form a drone writes it in, and
    /// `declared` reads it alike; no look-alike ever folds. Widening a head's shape far enough to read a
    /// look-alike, or a producer changing its id's shape, fails here.
    #[test]
    fn every_producer_id_folds_and_no_look_alike_does() {
        let ids = producer_ids();
        let heads = [
            "L0a1b2c3d-1",
            "L0a1b2c3d-T",
            "Lses_ab12-T",
            "Lno-",
            "Lcorrect-",
            "LVwf_",
            "LVses_",
            "LVagents-",
            "LV2026-",
            "LV0199e0aa-",
            "LR",
            "java-",
            "c-",
            "v-",
            "I",
            "queen-",
            "q",
        ];
        for head in heads {
            assert!(ids.iter().any(|id| id.starts_with(head)), "no producer id starts with {head:?}: {ids:?}");
        }
        for id in &ids {
            for line in [format!("{id}: applies"), format!("- `{id}`: skip (not touched)"), format!("- **{id}: applies.**")] {
                let got = items(&line).unwrap_or_default();
                assert_eq!(got.first().map(|g| g.0), Some(id.as_str()), "{line:?}");
            }
            assert_eq!(crate::memory::declared(&format!("{id}: applies").to_lowercase(), &id.to_lowercase()), Some(true), "{id}");
        }
        for line in LOOK_ALIKES {
            assert_eq!(items(line), None, "{line:?}");
        }
    }

    /// The ids `producer_ids` builds, as `tests/fixtures/producer_ids.txt` holds them for the TypeScript
    /// folds (adapters/conformance/declarations.test.ts folds each in every copy): a producer that changes
    /// its shape fails here until the file is rewritten (`BORG_BLESS=1`), and then the TypeScript folds
    /// are held to the new shape.
    #[test]
    fn the_produced_ids_fixture_holds_what_the_producers_build() {
        const HEADER: &str = "# Ids built by borg's producers themselves (crates/borg/src/fold.rs `producer_ids`), one per line:\n\
            # every head a declaration can name. Generated: the Rust test fails when it differs, and\n\
            # `BORG_BLESS=1 cargo test -p borg-ai --lib fold::` rewrites it. Every TypeScript fold folds each\n\
            # (adapters/conformance/declarations.test.ts). Every id is synthetic.\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/producer_ids.txt");
        let want = format!("{HEADER}{}\n", producer_ids().join("\n"));
        if std::env::var_os("BORG_BLESS").is_some() {
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(have, want, "tests/fixtures/producer_ids.txt is not what the producers build: BORG_BLESS=1 rewrites it");
    }

    #[test]
    fn the_summary_says_how_many_answered_and_applied() {
        let t = Tally { answered: 3, applies: 1 };
        assert_eq!(t.to_string(), "borg · 3 answered (1 applies)");
        assert_eq!(t.plus(Tally { answered: 1, applies: 1 }), Tally { answered: 4, applies: 2 });
        assert!(Tally::default().is_empty() && !t.is_empty());
    }
}
